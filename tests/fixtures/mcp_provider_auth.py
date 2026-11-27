#!/usr/bin/env python3
"""Check credential lookup on successive MCP requests at the curl boundary."""
import json
import os
from pathlib import Path
import sys

raw = sys.stdin.read()
if "--url" in sys.argv and "--write-out" in sys.argv:
    url = sys.argv[sys.argv.index("--url") + 1]
    assert "MCP-Protocol-Version: 2025-11-25" in sys.argv
    assert "Accept: application/json" in sys.argv
    with Path("metadata-requests").open("a") as log:
        print(url, file=log)
    issuer = "https://issuer.invalid/tenant"
    resource = {"resource": "https://mcp.invalid/", "authorization_servers": [issuer]}
    metadata = {"issuer": issuer, "authorization_endpoint": issuer + "/authorize",
                "token_endpoint": "https://issuer.invalid/token", "response_types_supported": ["code"]}
    if Path("issuer-mismatch").exists():
        metadata["issuer"] = "https://other.invalid"
    routes = {
        "https://mcp.invalid/.well-known/oauth-protected-resource": resource,
        "https://mcp.invalid/custom-resource": resource,
        issuer + "/.well-known/openid-configuration": metadata,
        "https://issuer.invalid/configured": metadata,
    }
    print(json.dumps(routes.get(url, {})))
    if url == "https://issuer.invalid/configured":
        print("302 https://issuer.invalid/tenant/.well-known/openid-configuration", end="")
    else:
        print("200 " if url in routes else "404 ", end="")
    sys.exit()
if 'url = "https://issuer.invalid/token"' in raw.splitlines():
    from urllib.parse import parse_qs
    opts = {k: json.loads(v) for k, v in (line.split(" = ", 1) for line in raw.splitlines())}
    assert parse_qs(opts["data-binary"]) == {
        "grant_type": ["refresh_token"], "refresh_token": ["refresh fixture"],
        "client_id": ["docs client"], "resource": ["https://mcp.invalid/"]}
    assert all("refresh fixture" not in arg for arg in sys.argv)
    if Path("token-error").exists():
        print(Path("token-error").read_text(), end="")
        sys.exit()
    print(json.dumps({"access_token": "stored-oauth-fixture", "refresh_token": "rotated-fixture",
                      "expires_in": 600, "token_type": "Bearer"}))
    print("200", end="")
    sys.exit()
if "--include" not in sys.argv:
    Path("request").write_text(raw)
    print("data: " + json.dumps({"choices": [{"delta": {"content": "done"}, "finish_reason": "stop"}]}) + "\n")
    sys.exit()
config = [line.split(" = ", 1) for line in raw.splitlines()]
headers = dict(json.loads(v).split(": ", 1) for k, v in config if k == "header")
opts = {k: json.loads(v) for k, v in config}
verb = sys.argv[sys.argv.index("--request")+1]
method = json.loads(opts["data-binary"]) if verb == "POST" else {}
if opts["url"].endswith("/challenge"):
    print('HTTP/1.1 403 Forbidden\r\nWWW-Authenticate: Bearer\terror="insufficient_scope"\r\nWWW-Authenticate: Basic realm="other"\r\n\r')
    sys.exit()
if opts["url"] == "https://mcp.invalid/oauth":
    if headers["authorization"] == "Bearer expired-fixture":
        assert method.get("method") == "initialize"
        path = Path(os.environ["PI_CODING_AGENT_DIR"], "mcp-auth.json")
        state = json.loads(path.read_text())
        key = "mcp__first_account|https://mcp.invalid/oauth"
        if "refresh_token" not in state[key]["tokens"]:
            state[key]["tokens"]["access_token"] = "stored-oauth-fixture"
        path.write_text(json.dumps(state))
        Path("initial-request").write_text(opts["data-binary"])
        print(Path("challenge-response").read_text() if Path("challenge-response").exists() else "HTTP/1.1 401 Unauthorized\r\n\r")
        sys.exit()
    if method.get("method") == "initialize" and Path("initial-request").exists():
        assert Path("initial-request").read_text() == opts["data-binary"]
    assert headers["authorization"] == "Bearer stored-oauth-fixture"
    if method.get("method") == "initialize":
        print("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r")
        print(json.dumps({"jsonrpc": "2.0", "id": method["id"], "result": {
            "serverInfo":{"name":"fixture","version":"1"},"protocolVersion": "2025-06-18", "capabilities": {}}}))
    elif verb == "GET":
        print("HTTP/1.1 405 Method Not Allowed\r\n\r")
    else:
        print("HTTP/1.1 202 Accepted\r\n\r")
    sys.exit()
assert opts["url"] == "https://mcp.invalid/rpc"
initial = method.get("method") == "initialize"
assert headers["authorization"] == ("Bearer fixture-original" if initial else "Bearer fixture-updated")
assert not any("fixture-original" in a or "fixture-updated" in a for a in sys.argv)
if initial:
    store = Path(os.environ["PI_CODING_AGENT_DIR"], "auth.json")
    auth = json.loads(store.read_text())
    auth["docs-login"]["key"] = "fixture-updated"
    store.write_text(json.dumps(auth))
    result = {"serverInfo":{"name":"fixture","version":"1"},"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}}
elif method.get("method") == "tools/list":
    result = {"tools": [{"name": "from_provider", "inputSchema":{"type":"object"}}]}
elif verb == "GET":
    print("HTTP/1.1 405 Method Not Allowed\r\n\r")
    sys.exit()
else:
    print("HTTP/1.1 202 Accepted\r\n\r")
    sys.exit()
print("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMCP-Session-Id: session\r\n\r")
print(json.dumps({"jsonrpc": "2.0", "id": method["id"], "result": result}))
