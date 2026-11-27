#!/usr/bin/env python3
import json
from pathlib import Path
import sys

config = sys.stdin.read()
Path("request").write_text(config)
request = json.loads(json.loads(next(line[14:] for line in config.splitlines() if line.startswith("data-binary = "))))
names = [d["function"]["name"] for d in request["tools"]]
listing, templates, read = "list_mcp_resources", "list_mcp_resource_templates", "read_mcp_resource"
assert names == [listing, templates, read], names
m = request["messages"][-1]
calls = [
    (listing, {}),
    (listing, {"server": "peer"}),
    (listing, {"server": "peer", "cursor": "second"}),
    (templates, {"server": "peer"}),
    (templates, {}),
    (read, {"server": "peer", "uri": "fixture://two"}),
]
i = 0 if m["role"] == "user" else int(m["tool_call_id"]) + 1
one = {"server": "peer", "uri": "fixture://one", "name": "fixture://one"}
two = {"server": "peer", "uri": "fixture://two", "name": "two"}
if i in range(1, 6):
    assert json.loads(m["content"]) == [
        {"resources": [one, two], "errors": [{"server": "unavailable", "error": "offline catalog"}]},
        {"server": "peer", "resources": [one], "nextCursor": "second"},
        {"server": "peer", "resources": [two]},
        {"server": "peer", "resourceTemplates": []},
        {"resourceTemplates": [{"server": "unavailable", "name": "document", "uriTemplate": "fixture://doc/{id}"}]},
    ][i-1], m
if i == len(calls):
    assert m["content"] == "the resource body"
    msg = {"role": "assistant", "content": "done"}
else:
    name, args = calls[i]
    msg = {"role": "assistant", "content": None, "tool_calls": [
        {"id": str(i), "type": "function", "function": {"name": name, "arguments": json.dumps(args)}}]}
for index, call in enumerate(msg.get("tool_calls", [])):
    call["index"] = index
print("data: " + json.dumps({"choices": [{"delta": msg, "finish_reason": "tool_calls" if msg.get("tool_calls") else "stop"}]}) + "\n")
