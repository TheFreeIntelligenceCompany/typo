#!/usr/bin/env python3
import json
import sys
line = next(line for line in sys.stdin if line.startswith("data-binary = "))
req = json.loads(json.loads(line.split(" = ", 1)[1]))
tools = {t["function"]["name"]:t["function"] for t in req["tools"]}
assert "ignored" not in tools and "untrusted" not in tools
system = req["messages"][0]["content"]
assert "- count: Add to the sum" in system and system.count("Supply a number.") == 1
assert "promptSnippet" not in tools["count"]
assert "executionMode" not in tools["count"]
prior = [m for m in req["messages"] if m["role"]=="tool"]
message = {"role":"assistant"}
if not prior:
    assert tools["hello"]["parameters"]["required"] == ["name"]
    assert tools["count"]["parameters"]["required"] == ["n"]
    calls = [("hello",{"name":"Rust"}),("count",{"n":"2"}),("count",{"n":3})]
    message["tool_calls"] = [{"id":str(i),"type":"function","function":{"name":n,"arguments":json.dumps(args)}} for i,(n,args) in enumerate(calls)]
else:
    assert [m["content"] for m in prior] == ["Hello, Rust!", "2", "5"], prior
    message["content"] = "done"
for index, call in enumerate(message.get("tool_calls", [])):
    call["index"] = index
print("data: " + json.dumps({"choices":[{"delta": message, "finish_reason": "tool_calls" if message.get("tool_calls") else "stop"}]}) + "\n")
