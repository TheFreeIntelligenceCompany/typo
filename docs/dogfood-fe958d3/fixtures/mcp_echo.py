#!/usr/bin/env python3
"""Minimal stdio MCP server with one tool."""
import json, sys
for line in sys.stdin:
    m = json.loads(line); i = m.get("id"); method = m.get("method")
    if i is None: continue
    if method == "initialize":
        r = {"protocolVersion": m["params"]["protocolVersion"], "capabilities": {"tools": {}}, "serverInfo": {"name": "echo", "version": "1"}}
    elif method == "tools/list":
        r = {"tools": [{"name": "stamp", "description": "Return the text with a stamp.", "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}}]}
    elif method == "tools/call":
        r = {"content": [{"type": "text", "text": "MCP-STAMP:" + m["params"]["arguments"].get("text", "")}]}
    else: r = {}
    print(json.dumps({"jsonrpc": "2.0", "id": i, "result": r}), flush=True)
