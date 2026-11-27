#!/usr/bin/env python3
import json
from pathlib import Path
import sys

config = sys.stdin.read()
Path("request").write_text(config)
wire = next(line[14:] for line in config.splitlines() if line.startswith("data-binary = "))
request = json.loads(json.loads(wire))
assert [t["function"]["name"] for t in request["tools"]] == ["codemode"]
assert "constrainedSampling" not in request["tools"][0]
scripts = [
    """
    const local = await models.getModelOfType("chat", "local-fixture", "notes");
    if (local.contextWindow !== 8192 || local.headers || local.apiKey) throw Error("Unexpected local metadata");
    const declared = await models.getModelsOfType("chat", "local-fixture");
    if (declared.map(m => m.id).join(",") !== "notes,archive") throw Error("Lost configured model order");
    const empty = await models.getAvailableOfType("chat", "local-fixture");
    if (empty.length || (await models.getModelOfType("chat", "local-fixture", "missing")) !== undefined)
        throw Error("Unexpected catalog availability");
    const classifiers = await models.getModelsOfType("classifier", "typesafe");
    if (!classifiers.some(m => m.id === "jev-latest" && m.type === "classifier")) throw Error("Missing classifier");
    const images = await models.getAvailableOfType("image", "openrouter");
    if (!images.length || images.some(m => m.type !== "image" || m.provider !== "openrouter"))
        throw Error("Missing image models");
    let rejected = false;
    try { await models.getModelsOfType("unknown"); } catch (e) { rejected = e.message.includes("Unknown model type"); }
    if (!rejected) throw Error("Invalid type accepted");
    const [hit] = await searchTools("echo", {namespace: "peer"});
    const ns = await describeNamespace("peer");
    if (!ns.tools.includes(hit.name)) throw Error("Missing namespace tool");
    const result = await tools[hit.name]({count: "9", flags:{ok:"true"}});
    text(result.content[0].text);
    store("count", 9);
    return typeof process;
    """,
    """text(load("count")); store("count", 99); throw Error("rollback");""",
    """if (load("count") !== 9) throw Error("failed writes leaked"); text("final"); exit(); text("unreachable");""",
]
last = request["messages"][-1]
turn = 0 if last["role"] == "user" else int(last["tool_call_id"]) + 1
if turn == 1:
    assert "Script completed" in last["content"] and "count=9" in last["content"] and "undefined" in last["content"], last
elif turn == 2:
    assert "Script failed" in last["content"] and "rollback" in last["content"], last
elif turn == 3:
    assert "Script completed" in last["content"] and "final" in last["content"] and "unreachable" not in last["content"], last
msg = {"role": "assistant", "content": "done"}
if turn < len(scripts):
    msg.update(content=None, tool_calls=[{"id": str(turn), "type": "function", "function": {
        "name": "codemode", "arguments": json.dumps({"code": scripts[turn]})
    }}])
for index, call in enumerate(msg.get("tool_calls", [])):
    call["index"] = index
print("data: " + json.dumps({"choices": [{"delta": msg, "finish_reason": "tool_calls" if msg.get("tool_calls") else "stop"}]}) + "\n")
