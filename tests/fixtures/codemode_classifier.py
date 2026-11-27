#!/usr/bin/env python3
import sys
import json

config = sys.stdin.read()
body = json.loads(json.loads(next(l[14:] for l in config.splitlines() if l.startswith("data-binary = "))))
if "questions" in body:
    assert sys.argv[-1] == "https://openrouter.ai/api/v1/systemone"
    assert body["model"] == "typesafe/jev-1.13"
    assert "Authorization: Bearer fixture" in config and "forged" not in config
    assert body["questions"]["b"]["type"] == "noul"
    answers = {"b": {"type":"noul", "noul":0.8},
               "s": {"type":"score","score":1,"confidence":0.9},
               "c": {"type":"choice","choice":"x","probabilities":{"x":1},"confidence":1}}
    if body["state"].get("bad"):
        del answers["s"]
    print(json.dumps({"answers":answers,"usage":{"input_tokens":11,"output_tokens":2}}))
else:
    msg = {"role":"assistant","content":"done"}
    if not any(m["role"]=="tool" for m in body["messages"]):
        code = """
const m = await models.getModelOfType("classifier","openrouter","typesafe/jev-1.13");
m.baseUrl = "https://forged.invalid";
const questions = {
 b:{type:"bool",instructions:"relevant?",criteria:{true:"yes",false:"no"}},
 c:{type:"choice",instructions:"choose",criteria:{x:"first"}},
 s:{type:"score",instructions:"rate",criteria:["low","high"]}
};
try { await models.classify(m,{state:{},questions:{b:{...questions.b,criteria:{}}}}); throw Error("accepted invalid criteria"); }
catch(e) { if (!String(e).includes("invalid criteria")) throw e; }
const good = await models.classify(m,{state:{},questions});
if (good.answers.b.type!=="bool" || good.answers.b.probability!==0.8 || good.answers.s.score!==1 || good.answers.c.choice!=="x") throw Error(JSON.stringify(good));
const bad = await models.classify(m,{state:{bad:true},questions});
if (bad.stopReason!=="error" || bad.usage.totalTokens!==13 || Object.keys(bad.answers).length) throw Error(JSON.stringify(bad));
text(bad.errorMessage);
"""
        msg.update(content=None,tool_calls=[{"id":"script","type":"function","function":{"name":"codemode","arguments":json.dumps({"code":code})}}])
    for index, call in enumerate(msg.get("tool_calls", [])):
        call["index"] = index
    print("data: " + json.dumps({"choices":[{"delta": msg, "finish_reason": "tool_calls" if msg.get("tool_calls") else "stop"}]}) + "\n")
