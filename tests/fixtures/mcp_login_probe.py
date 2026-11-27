#!/usr/bin/env python3
"""A streamable HTTP peer for the MCP login preflight tests."""
import json
import sys

config = {}
headers = {}
for line in sys.stdin:
    key, raw = line.split(" = ", 1)
    value = json.loads(raw)
    if key == "header":
        name, content = value.split(": ", 1)
        headers[name.lower()] = content
    else:
        config[key] = value
url = config["url"]
with open("connections", "a") as log:
    print(url, file=log)
if url.endswith("/missing"):
    print("HTTP/1.1 404 Not Found\r\n\r")
    sys.exit()
assert headers["authorization"] == "Bearer fixture-token"
if "--request" in sys.argv and sys.argv[sys.argv.index("--request") + 1] == "GET":
    print("HTTP/1.1 405 Method Not Allowed\r\n\r")
    sys.exit()
request = json.loads(config["data-binary"])
if request["method"] == "initialize":
    result = {"serverInfo":{"name":"fixture","version":"1"},"protocolVersion":"2025-11-25", "capabilities":{"tools":{}}}
elif request["method"] == "tools/list":
    result = {"tools":[{"name":"search","inputSchema":{"type":"object"}}, {"name":"read","inputSchema":{"type":"object"}}]}
else:
    print("HTTP/1.1 202 Accepted\r\n\r")
    sys.exit()
print("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r")
print(json.dumps({"jsonrpc":"2.0", "id":request["id"], "result":result}))
