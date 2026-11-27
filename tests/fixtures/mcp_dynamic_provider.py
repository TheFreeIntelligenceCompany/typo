#!/usr/bin/env python3
import json
import sys
import time
from pathlib import Path

config = sys.stdin.read()
payload = next(line.removeprefix("data-binary = ") for line in config.splitlines() if line.startswith("data-binary = "))
request = json.loads(json.loads(payload))
names = [tool["function"]["name"] for tool in request.get("tools", [])]
messages = request["messages"]
old = "mcp__peer__old"
new = "mcp__peer__new"

def call(name, number):
    return {"id": f"call-{number}", "type": "function",
            "function": {"name": name, "arguments": json.dumps({"count": number})}}

if messages[-1].get("content") == [{"type": "text", "text": "publish from idle"}]:
    assert names == ["read"]
    Path("publish-tool").touch()
    deadline = time.monotonic() + 5
    while not Path("published-tool").exists():
        assert time.monotonic() < deadline
        time.sleep(0.005)
    response = {"role": "assistant", "content": None, "tool_calls": [call("mcp__peer__arrived", 4)]}
elif messages[-1].get("tool_call_id") == "call-4":
    assert names == ["read", "mcp__peer__arrived"]
    assert messages[-1]["content"] == "count=4"
    response = {"role": "assistant", "content": "arrived"}
elif messages[-1]["role"] == "user":
    assert names == [old], names
    response = {"role": "assistant", "content": None, "tool_calls": [call(old, 1), call(old, 2)]}
elif messages[-1]["tool_call_id"] == "call-2":
    assert names == [new], names
    assert messages[-1]["content"] == f"Tool {old} not found"
    response = {"role": "assistant", "content": None, "tool_calls": [call(new, 3)]}
else:
    assert messages[-1]["content"] == "count=3"
    response = {"role": "assistant", "content": "done"}
Path("request").write_text(config)
for index, call in enumerate(response.get("tool_calls", [])):
    call["index"] = index
print("data: " + json.dumps({"choices": [{"delta": response, "finish_reason": "tool_calls" if response.get("tool_calls") else "stop"}]}) + "\n")
