import json,sys,collections
# usage: stats.py typo.jsonl | cc.json
p=sys.argv[1]
if p.endswith(".jsonl"):
    tools=collections.Counter(); errs=[]; cost=0; msgs=0; stops=[]
    for l in open(p):
        try: e=json.loads(l)
        except: continue
        t=e.get("type")
        if t=="tool_execution_start": tools[e.get("toolName")]+=1
        if t=="tool_execution_end" and e.get("isError"): errs.append((e.get("toolName"),json.dumps(e.get("result"))[:200]))
        if t=="message_end":
            m=e.get("message",{})
            if m.get("role")=="assistant":
                msgs+=1; u=m.get("usage",{}); c=u.get("cost")
                cost+= c.get("total",0) if isinstance(c,dict) else (c or 0)
                if m.get("stopReason") not in ("toolUse","stop"): stops.append((m.get("stopReason"),str(m.get("errorMessage"))[:200]))
    print("typo: tool calls",sum(tools.values()),dict(tools),"assistant msgs",msgs,"cost",round(cost,4))
    print("tool errors:",len(errs)); [print("  ",x) for x in errs[:8]]
    print("abnormal stops:",stops)
else:
    j=json.load(open(p))
    print("cc: turns",j.get("num_turns"),"cost",j.get("total_cost_usd"),"dur_ms",j.get("duration_ms"),"is_error",j.get("is_error"),"stop",j.get("terminal_reason"),"denials",len(j.get("permission_denials",[])))
    print("result:",str(j.get("result"))[:1500])
if p.endswith(".jsonl"):
    last=""
    for l in open(p):
        try: e=json.loads(l)
        except: continue
        if e.get("type")=="message_end":
            m=e.get("message",{})
            if m.get("role")=="assistant":
                tx="".join(c.get("text","") for c in m.get("content",[]) if isinstance(c,dict) and c.get("type")=="text")
                if tx.strip(): last=tx
    print("final text:",last[:1500])
