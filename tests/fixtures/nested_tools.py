#!/usr/bin/env python3
"""Mock model that calls one tool, then reports the tool result as its answer."""
import json
import os
import sys

line = next(line for line in sys.stdin if line.startswith("data-binary = "))
req = json.loads(json.loads(line[14:]))
prior = [m for m in req["messages"] if m["role"] == "tool"]
message = {"role": "assistant"}
if not prior:
    message["tool_calls"] = [{
        "id": "call_1",
        "type": "function",
        "function": {
            "name": os.environ.get("NESTED_TOOL", "outer"),
            "arguments": os.environ.get("NESTED_ARGS", "{}"),
        },
    }]
    for number, extra in enumerate(filter(None, os.environ.get("NESTED_EXTRA", "").split(",")), 2):
        message["tool_calls"].append({
            "id": f"call_{number}",
            "type": "function",
            "function": {"name": extra, "arguments": "{}"},
        })
else:
    texts = []
    for m in prior:
        content = m["content"]
        texts.append(content if isinstance(content, str)
                     else "".join(block.get("text", "") for block in content if isinstance(block, dict)))
    message["content"] = "RESULT:" + " | ".join(texts)
for index, call in enumerate(message.get("tool_calls", [])):
    call["index"] = index
print("data: " + json.dumps({"choices": [{"delta": message, "finish_reason":
      "tool_calls" if message.get("tool_calls") else "stop"}]}) + "\n")
