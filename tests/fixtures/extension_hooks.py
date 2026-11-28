#!/usr/bin/env python3
import json
import sys
line = next(line for line in sys.stdin if line.startswith("data-binary = "))
req = json.loads(json.loads(line[14:]))
prior = [m for m in req["messages"] if m["role"]=="tool"]
def call(id, name, **params):
    return {"id":id,"type":"function","function":{"name":name,"arguments":json.dumps(params)}}
if not prior:
    calls = [call("bad","write",path="protected",content="bad"),
             call("ok","write",path="allowed",content="initial"),
             call("nested","codemode",code='text(await tools.bash({command:"printf value"}));'),
             call("readfail","read",path="missing"),
             call("invalid","write",path="ignored"),call("exception","write",path="throw",content="bad")]
else:
    assert len(prior)==6,prior
    texts=[m["content"] for m in prior]
    assert texts[0]=="protected file" and texts[1]=="changed by hooks",texts
    assert texts[2].endswith("Output:\n\nreplacement") and texts[3]=="recovered",texts
    assert "Validation failed" in texts[4] and texts[5]=="handler exception",texts
    calls=[call("last","write",path="finish",content="bad")]
for index, call in enumerate(calls):
    call["index"] = index
print("data: " + json.dumps({"choices":[{"delta":{"content":None,"tool_calls":calls},"finish_reason":"tool_calls"}]}) + "\n")
