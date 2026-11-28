#!/usr/bin/env python3
import json
import sys

config = sys.stdin.read()
request = json.loads(json.loads(next(line[14:] for line in config.splitlines() if line.startswith("data-binary = "))))
names = [t["function"]["name"] for t in request["tools"]]
messages = request["messages"]
assert "- mcp__peer (tool_search)" in messages[0]["content"]
name = "mcp__peer__echo_count"
anchored = request["model"] == "fixture/anchored"
resumed = messages[-1].get("content") == [{"type": "text", "text": "resume check"}]
if anchored:
    declarations = [m for m in messages if "tools" in m]
    assert names == ["tool_search"]
    if len(messages) > 2 and not resumed:
        assert len(declarations) == 1
        declaration = declarations[0]
        assert declaration["role"] == "system"
        assert [t["function"]["name"] for t in declaration["tools"]] == [name]
        assert messages[messages.index(declaration)-1]["tool_call_id"] == "tool_search"
    else:
        assert not declarations
    messages = [m for m in messages if "tools" not in m]
assert "mcp__peer__edit" not in names
if resumed:
    assert name not in names
    response = {"role": "assistant", "content": "restored"}
elif messages[-1]["role"] == "user":
    assert names == ["tool_search"]
    call, args = "tool_search", {"query": "counts", "limit": 1}
elif messages[-1].get("tool_call_id") == "tool_search":
    assert anchored or names == ["tool_search", name]
    assert messages[-1]["content"] == "Loaded 1 tool. They are available from your next call:\n- mcp__peer__echo_count: Echo the count"
    call, args = name, {"count": 9}
else:
    assert messages[-1]["content"] == "count=9"
    response = {"role": "assistant", "content": "success"}
if "response" not in globals():
    response = {"role": "assistant", "content": None, "tool_calls": [{
        "id": call, "type": "function", "function": {"name": call, "arguments": json.dumps(args)}}]}
for index, call in enumerate(response.get("tool_calls", [])):
    call["index"] = index
print("data: " + json.dumps({"choices": [{"delta": response, "finish_reason": "tool_calls" if response.get("tool_calls") else "stop"}]}) + "\n")
