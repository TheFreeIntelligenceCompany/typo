#!/usr/bin/env python3
import json
import sys
from pathlib import Path

config = sys.stdin.read()
payload = next(line.removeprefix("data-binary = ") for line in config.splitlines()
               if line.startswith("data-binary = "))
request = json.loads(json.loads(payload))
messages = request["messages"]
names = [tool["function"]["name"] for tool in request.get("tools", [])]


def call(name, label, number):
    return {"id": f"call-{number}", "type": "function",
            "function": {"name": name, "arguments": json.dumps({"label": label})}}


last = messages[-1]
if last["role"] == "user":
    assert names == ["mcp__peer__probe"], names
    response = {"role": "assistant", "content": None,
                "tool_calls": [call("mcp__peer__probe", "crash", 1)]}
elif last.get("tool_call_id") == "call-1":
    assert names == ["mcp__peer__probe"], names
    assert last["content"] == 'MCP connection closed: server "peer" stopped: lifecycle crash', last["content"]
    response = {"role": "assistant", "content": None,
                "tool_calls": [call("mcp__peer__probe", "after-crash", 2)]}
else:
    assert last.get("tool_call_id") == "call-2", last
    assert last["content"] == "ok:after-crash", last["content"]
    assert names == ["mcp__peer__revived"], names
    response = {"role": "assistant", "content": "restarted"}

Path("request").write_text(config)
for index, tool_call in enumerate(response.get("tool_calls", [])):
    tool_call["index"] = index
print("data: " + json.dumps({"choices": [{
    "delta": response,
    "finish_reason": "tool_calls" if response.get("tool_calls") else "stop",
}]}) + "\n")
