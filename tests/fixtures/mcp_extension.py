#!/usr/bin/env python3
"""MCP peer and HTTP fixture for the extension parity tests.

stdio mode answers initialize/tools/list/tools/call. HTTP mode is a tiny
streamable-HTTP server whose failure mode is selected by MCP_HTTP_MODE.
State is written below MCP_STATE so Rust tests can assert handshakes and
request ordering across reconnects.
"""
import json
import os
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

STATE = Path(os.environ["MCP_STATE"])
STATE.mkdir(parents=True, exist_ok=True)
LOCK = threading.Lock()


def bump(name):
    with LOCK:
        path = STATE / name
        with path.open("a") as file:
            file.write("x\n")


def append(name, record):
    with LOCK:
        with (STATE / name).open("a") as file:
            file.write(json.dumps(record) + "\n")


def send(message):
    print(json.dumps(dict(jsonrpc="2.0", **message)), flush=True)


def stdio():
    no_tools = os.environ.get("MCP_NO_TOOLS") == "1"
    for line in sys.stdin:
        request = json.loads(line)
        method = request.get("method")
        if method == "initialize":
            bump("inits")
            send({"id": request["id"], "result": {
                "protocolVersion": "2025-11-25",
                "capabilities": {"prompts": {}} if no_tools else {"tools": {}},
                "serverInfo": {"name": "fixture", "version": "1"}}})
        elif method == "tools/list":
            bump("tools-list")
            if no_tools:
                send({"id": request["id"], "error": {
                    "code": -32601, "message": "Method not found"}})
            else:
                send({"id": request["id"], "result": {"tools": [{
                    "name": "probe", "description": "Probe",
                    "inputSchema": {"type": "object", "properties": {
                        "label": {"type": "string"}}}}]}})
        elif method == "tools/call":
            label = request["params"]["arguments"].get("label", "ok")
            if label == "write-log":
                for fields in ({"level": "warning", "logger": "db", "data": "slow\nquery"},
                               {"level": "error", "data": {"code": 7}}):
                    send({"method": "notifications/message", "params": fields})
            text = os.getcwd() if label == "cwd" else label
            send({"id": request["id"], "result": {
                "content": [{"type": "text", "text": text}]}})
        elif method == "resources/list":
            send({"id": request["id"], "result": {
                "resources": [{"uri": "docs://a", "name": "Doc A"}]}})
        elif method == "resources/templates/list":
            send({"id": request["id"], "result": {"resourceTemplates": []}})
        elif method == "resources/read":
            send({"id": request["id"], "result": {"contents": [{
                "uri": request["params"]["uri"], "text": "ok"}]}})
        elif method == "ping":
            send({"id": request["id"], "result": {}})
        elif "id" in request:
            send({"id": request["id"], "error": {
                "code": -32601, "message": "Method not found"}})


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def body(self):
        length = int(self.headers.get("Content-Length", 0))
        return self.rfile.read(length) if length else b""

    def reply(self, status, payload=None, headers=None):
        data = b"" if payload is None else json.dumps(payload).encode()
        self.send_response(status)
        if payload is not None:
            self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        for key, value in (headers or {}).items():
            self.send_header(key, value)
        self.end_headers()
        if data:
            self.wfile.write(data)

    def do_GET(self):
        append("requests", {"method": "GET", "path": self.path})
        if self.path.startswith("/.well-known/"):
            self.reply(404)
        else:
            self.reply(405)

    def do_DELETE(self):
        append("requests", {"method": "DELETE"})
        self.reply(202)

    def do_POST(self):
        request = json.loads(self.body() or b"{}")
        method = request.get("method")
        session = self.headers.get("Mcp-Session-Id")
        append("requests", {
            "method": method, "session": session,
            "authorization": self.headers.get("Authorization")})
        if method == "initialize":
            count = len((STATE / "inits").read_text().splitlines()) if (STATE / "inits").exists() else 0
            bump("inits")
            if MODE == "transient" and count == 0:
                self.reply(503, {"error": "temporarily unavailable"})
                return
            if MODE == "permanent":
                self.reply(400, {"error": "bad request"})
                return
            if MODE == "oauth":
                self.reply(401, {"error": "sign in"}, {
                    "WWW-Authenticate": 'Bearer resource_metadata="%s/.well-known/oauth-protected-resource"' % BASE})
                return
            capabilities = {"tools": {}}
            if MODE == "resource-retry":
                capabilities["resources"] = {}
            self.reply(200, {"jsonrpc": "2.0", "id": request["id"], "result": {
                "protocolVersion": request.get("params", {}).get("protocolVersion", "2025-11-25"),
                "capabilities": capabilities,
                "serverInfo": {"name": "fixture", "version": "1"}}},
                {"Mcp-Session-Id": "s%d" % (count + 1)})
            return
        if method == "notifications/initialized":
            self.reply(202)
            return
        if MODE == "session-expire" and method == "tools/call" and session == "s1":
            self.reply(404, {"error": "session expired"})
            return
        if MODE == "resource-retry" and method == "resources/read":
            bump("resource-reads")
            if len((STATE / "resource-reads").read_text().splitlines()) == 1:
                self.reply(502, {"error": "bad gateway"})
                return
            self.reply(200, {"jsonrpc": "2.0", "id": request["id"], "result": {
                "contents": [{"uri": request["params"]["uri"], "text": "ok"}]}})
            return
        if MODE == "resource-retry" and method == "tools/call":
            bump("tool-calls")
            self.reply(502, {"error": "bad gateway"})
            return
        if method == "tools/list":
            result = {"tools": [{"name": "probe", "description": "Probe",
                                 "inputSchema": {"type": "object"}}]}
        elif method == "tools/call":
            label = request.get("params", {}).get("arguments", {}).get("label", "ok")
            result = {"content": [{"type": "text", "text": label}]}
        elif method == "resources/list":
            result = {"resources": [{"uri": "docs://a", "name": "Doc A"}]}
        elif method == "resources/templates/list":
            result = {"resourceTemplates": []}
        elif method == "resources/read":
            result = {"contents": [{"uri": request["params"]["uri"], "text": "ok"}]}
        elif method == "ping":
            result = {}
        else:
            self.reply(200, {"jsonrpc": "2.0", "id": request.get("id"),
                             "error": {"code": -32601, "message": "Method not found"}})
            return
        self.reply(200, {"jsonrpc": "2.0", "id": request["id"], "result": result})


def http():
    global MODE, BASE
    MODE = os.environ.get("MCP_HTTP_MODE", "ok")
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    BASE = "http://127.0.0.1:%d" % server.server_port
    (STATE / "port").write_text(str(server.server_port))
    # A test that panics or is killed never stops this server, so it stops itself.
    parent = os.getppid()
    threading.Thread(target=server.serve_forever, daemon=True).start()
    while os.getppid() == parent:
        time.sleep(0.2)


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "http":
        http()
    else:
        stdio()
