#!/usr/bin/env python3
import json,pathlib,sys
cfg=sys.stdin.read()
body=json.loads(json.loads(next(l[14:] for l in cfg.splitlines() if l.startswith("data-binary = "))))
url=sys.argv[-1]
if url.endswith("/chat/completions"):
    if not any(m["role"]=="tool" for m in body["messages"]):
        script="""
const m=await models.getModelOfType("classifier","fixture-local","small");
const q={b:{type:"bool",instructions:"Is this useful?",criteria:{true:"useful",false:"irrelevant"}},c:{type:"choice",instructions:"choose",criteria:{first:"bright",second:"dark"}},s:{type:"score",instructions:"rate",criteria:["low","high"]}};
const res=await models.classify(m,{state:{text:"state marker"},questions:q});
if(res.stopReason!=="stop" || Math.abs(res.answers.b.probability-0.75)>1e-5 || res.answers.c.choice!=="first" || Math.abs(res.answers.s.score-0.25)>1e-5) throw Error(JSON.stringify(res));
const bad=await models.classify(m,{state:{text:"state marker"},questions:{b:q.b, c:{...q.c,criteria:{only:"one"}}}});
if(bad.stopReason!=="error" || Object.keys(bad.answers).length || !bad.errorMessage.includes("2 to 62")) throw Error(JSON.stringify(bad));
for(const [marker, expected] of [["busy-limit","61s retry delay"],["no-retry","llama.cpp error (503): maintenance"]]){
 const failure=await models.classify(m,{state:{marker},questions:{b:q.b}});
 if(failure.stopReason!=="error" || Object.keys(failure.answers).length || !failure.errorMessage.includes(expected)) throw Error(JSON.stringify(failure));
}
text("classified by next token");
"""
        message={"role":"assistant","content":None,"tool_calls":[{"id":"test","type":"function","function":{"name":"codemode","arguments":json.dumps({"code":script})}}]}
    else:
        assert "classified by next token" in str(body["messages"][-1]),body["messages"][-1]
        message={"role":"assistant","content":"done"}
    for index, call in enumerate(message.get("tool_calls", [])):
        call["index"] = index
    print("data: " + json.dumps({"choices":[{"delta": message, "finish_reason": "tool_calls" if message.get("tool_calls") else "stop"}]}) + "\n")
else:
    assert url.startswith("http://local.invalid/") and "/v1/" not in url
    assert body["model"]=="small"
    with open("llama-requests","a") as f: print(url.rsplit("/",1)[-1],file=f)
    if not pathlib.Path("llama-busy").exists():
        pathlib.Path("llama-busy").touch()
        print("HTTP/1.1 503 Busy\r\nRetry-After-Ms: 1\r\n\r\nloading")
        sys.exit(22)
    if url.endswith("/apply-template"):
        prompt=body["messages"][1]["content"]
        if "busy-limit" in prompt or "no-retry" in prompt:
            header="Retry-After: 61" if "busy-limit" in prompt else "X-Should-Retry: false"
            print(f"HTTP/1.1 503 Unavailable\r\n{header}\r\n\r\nmaintenance")
            sys.exit(22)
    print("HTTP/1.1 200 OK\r\n\r")
    if url.endswith("/tokenize"):
        text=body["content"]
        assert not body["add_special"] and not body["parse_special"]
        ids={"Yes":11,"No":12,"A":21,"B":22,"0":31,"1":32}
        assert text.startswith("\n")
        result={"tokens":[{"id":8}]+([ids[text[1:]]] if len(text)>1 else [])}
    elif url.endswith("/apply-template"):
        assert body["chat_template_kwargs"]=={"enable_thinking":False}
        text=body["messages"][1]["content"]
        assert text.count("state marker")==2 and "answer each" in text
        result={"prompt":"fixture<think>"}
    else:
        assert url.endswith("/completion") and body["prompt"].endswith("<think></think>")
        assert body["n_predict"]==1 and body["temperature"]==0 and not body["post_sampling_probs"]
        top=([{"id":i,"logprob":-0.1} for i in (11,21,31)] +
             ([{"id":i,"logprob":-1.1986123} for i in (12,22,32)] if body["n_probs"]==4096 else []))
        result={"completion_probabilities":[{"top_logprobs":top}]}
    print(json.dumps(result))
