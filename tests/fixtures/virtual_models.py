"""Route real CLI prompts to physical fixture models through an extension router."""
import base64
import json
import os
from pathlib import Path
import select
import subprocess
import time
import sys
import tempfile

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    agent = root / "agent"
    agent.mkdir()
    session = root / "routed.jsonl"
    env = dict(HOME=tmp, PI_CODING_AGENT_DIR=str(agent), PATH=tmp + os.pathsep + os.environ["PATH"])
    cli = [sys.argv[1], "--offline"]
    (agent / "models.json").write_text(json.dumps({"providers": {"fixture": {
        "api": "openai-completions", "baseUrl": "https://fixture.invalid/v1", "apiKey": "fixture-key",
        "models": [{"id": "small", "reasoning": False, "contextWindow": 4096}, {"id": "large", "reasoning": True, "contextWindow": 8192}]
    }}}))
    (agent / "settings.json").write_text(json.dumps({"retry": {"enabled": False}, "compaction":{"keepRecentTokens":2,"reserveTokens":128}}))
    curl = root / "curl"
    curl.write_text(f"#!{sys.executable}\n"+r"""
import json, sys
from pathlib import Path
config=sys.stdin.read().splitlines()
body=json.loads(json.loads(next(s[14:] for s in config if s.startswith("data-binary = "))))
with Path("physical-requests").open("a") as out: print(json.dumps(body),file=out)
if Path("send-tool").exists():
    Path("send-tool").unlink()
    message={"role":"assistant","content":None,"tool_calls":[{"id":"read-probe","type":"function",
             "function":{"name":"read","arguments":json.dumps({"path":"probe.png"})}}]}
    for index, call in enumerate(message.get("tool_calls", [])):
        call["index"] = index
    print("data: " + json.dumps({"choices":[{"delta":message,"finish_reason":"tool_calls"}]}) + "\n")
elif Path("fail-physical").exists():
    Path("fail-physical").unlink()
    print('data: {"choices":[{"delta":{"content":"partial fixture answer"}}]}\n')
    print('data: {"error":{"message":"503 fixture unavailable"}}\n')
else:
    print("data: " + json.dumps({"choices":[{"delta":{"content":"answered by "+body["model"]},"finish_reason":"stop"}]}) + "\n")
""")
    curl.chmod(0o755)
    router = root / "router.mjs"
    router.write_text(r'''
import fs from "node:fs";
export default pi => {
    pi.registerVirtualModel({
        provider:"router", id:"auto", name:"Alternating fixture", thinkingLevels:["low","high"],
        async route(request, ctx) {
            const {state, previous, model, thinkingLevel, reason} = request;
            fs.appendFileSync("routes", JSON.stringify({
                state, previous:previous && [previous.model.provider,previous.model.id,previous.thinkingLevel],
                selected:[model.provider,model.id,thinkingLevel], ctx:[ctx.model.provider,ctx.model.id,ctx.thinkingLevel],
                reason, roles:request.messages.map(m=>m.role),
                failed:request.failed && {model:request.failed.model.id,level:request.failed.thinkingLevel,
                    stop:request.failed.message.stopReason,error:request.failed.message.errorMessage},
                containsError:request.messages.some(m=>m.role==="assistant" && m.stopReason==="error")
            })+"\n");
            if (reason==="direct") {
                return {model:ctx.modelRegistry.find("fixture","small"),thinkingLevel:"off",state:{n:999}};
            }
            if (fs.existsSync("throw")) throw Error("fixture refused this route");
            if (fs.existsSync("self")) return {model,thinkingLevel};
            if (fs.existsSync("no-key")) {
                const locked=ctx.modelRegistry.getAll().find(m=>m.provider==="anthropic");
                if (!locked) throw Error("missing physical test model");
                return {model:locked,thinkingLevel};
            }
            const n=state?.n ?? 0;
            const targetId = n%2===0 ? "small" : "large";
            const target = ctx.modelRegistry.getAvailable().find(m => m.provider === "fixture" && m.id === targetId);
            if (!target || target !== ctx.modelRegistry.find("fixture", targetId)) {
                throw Error("available model differs from registry lookup");
            }
            return {model:target,
                    thinkingLevel:"high", state:{n:n+1}};
        }
    });
};
''')
    def run(args, stdin=None):
        return subprocess.run([*cli,*args], cwd=tmp, env=env, input=stdin,
                              text=True, capture_output=True, timeout=20)

    def prompt(text, *selection, extension=True):
        args=["--mode","json","--session",str(session)]
        if extension: args+=["-e",str(router)]
        result=run([*args,*selection,text])
        events=[json.loads(line) for line in result.stdout.splitlines()]
        responses=[e["message"] for e in events if e["type"]=="message_end" and e["message"]["role"]=="assistant"]
        assert responses,(result.returncode,result.stderr,result.stdout)
        return responses[-1]

    def records(name):
        return [json.loads(s) for s in (root/name).read_text().splitlines()]

    def rpc(command):
        args = [*cli, "--mode", "rpc", "--session", str(session), "-e", str(router)]
        proc = subprocess.Popen(args, cwd=tmp, env=env, stdin=subprocess.PIPE,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            proc.stdin.write((json.dumps({"type": command}) + "\n").encode())
            proc.stdin.flush()
            deadline = time.monotonic() + 20
            pending = bytearray()
            while True:
                assert select.select([proc.stdout], [], [], max(0, deadline-time.monotonic()))[0], command
                chunk = os.read(proc.stdout.fileno(), 65536)
                assert chunk, (command, proc.poll())
                pending.extend(chunk)
                while b"\n" in pending:
                    line, _, rest = pending.partition(b"\n")
                    pending = rest
                    event = json.loads(line)
                    if event.get("command") == command:
                        assert event["success"], event
                        return event["data"]
        finally:
            proc.stdin.close()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
            proc.stdout.close()
            proc.stderr.close()

    first=prompt("first", "--provider","router","--model","auto","--thinking","high")
    assert (first["provider"],first["model"],first["thinkingLevel"]) == ("fixture","small","off"),first
    selected=rpc("get_state")
    assert (selected["model"]["provider"],selected["model"]["id"],selected["thinkingLevel"]) == ("router","auto","high"),selected

    assert rpc("get_session_stats")["contextUsage"]["contextWindow"] == 4096

    second=prompt("second")
    assert (second["provider"],second["model"],second["thinkingLevel"]) == ("fixture","large","high"),second
    assert rpc("get_session_stats")["contextUsage"]["contextWindow"] == 8192
    routes=records("routes")
    assert len(routes)==2,routes
    for route in routes:
        assert route["selected"]==route["ctx"]==["router","auto","high"],route
        assert route["reason"]=="user" and "user" in route["roles"],route
    assert routes[0].get("state") is None and routes[0].get("previous") is None,routes
    assert routes[1]["state"]=={"n":1} and routes[1]["previous"]==["fixture","small","off"],routes
    history=records("routed.jsonl")
    assert [(e["provider"],e["modelId"]) for e in history if e["type"]=="model_change"] == [("router","auto")],history
    assert [e["thinkingLevel"] for e in history if e["type"]=="thinking_level_change"][-1]=="high",history

    compacted=rpc("compact")
    assert "answered by small" in compacted["summary"],compacted
    direct_routes=records("routes")[2:]
    assert direct_routes and all(r["reason"]=="direct" and r.get("state") is None for r in direct_routes),direct_routes
    physical_before_errors=[r["model"] for r in records("physical-requests")]
    assert physical_before_errors[:2]==["small","large"] and set(physical_before_errors[2:])=={"small"},physical_before_errors

    for failure in ("throw","self","no-key"):
        (root/failure).touch()
        error=prompt("route error "+failure)
        (root/failure).unlink()
        assert (error["provider"],error["model"],error["stopReason"])==("router","auto","error"),error
        assert error["errorMessage"],error
        if failure=="throw": assert "fixture refused this route" in error["errorMessage"],error
        if failure=="no-key": assert "anthropic" in error["errorMessage"].lower(),error
    assert [r["model"] for r in records("physical-requests")]==physical_before_errors
    assert all(r["state"]=={"n":2} for r in records("routes")[-3:]),records("routes")
    assert all(set(r["roles"]) <= {"system", "user", "assistant", "toolResult"} for r in records("routes")), records("routes")
    last=prompt("without router", extension=False)
    assert (last["provider"],last["model"],last["stopReason"])==("fixture","large","stop"),last


    session=root/"lifecycle.jsonl"
    start=len(records("routes"))
    (agent/"settings.json").write_text(json.dumps({"retry":{"enabled":True,"maxRetries":1,"baseDelayMs":1}}))
    (root/"probe.png").write_bytes(base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNgYGD4DwABBAEAX+XDSwAAAABJRU5ErkJggg=="))
    (root/"send-tool").touch()
    answer=prompt("read the probe","--provider","router","--model","auto","--thinking","high","--tools","read")
    assert (answer["model"],answer["stopReason"])==("large","stop"),answer
    first,continuation=records("routes")[start:]
    assert first["reason"]=="user" and not first.get("previous"),first
    assert continuation["reason"]=="continuation" and continuation["roles"][-1]=="toolResult",continuation
    assert continuation["state"]=={"n":1} and continuation["previous"]==["fixture","small","off"],continuation
    result=next(entry["message"] for entry in records("lifecycle.jsonl") if entry.get("message",{}).get("role")=="toolResult")
    assert any("Current model does not support images" in block.get("text","") for block in result["content"]),result

    (root/"fail-physical").touch()
    recovered=prompt("retry the failed dispatch")
    assert (recovered["model"],recovered["stopReason"])==("large","stop"),recovered
    user,retry=records("routes")[start+2:]
    assert user["reason"]=="user" and user["state"]=={"n":2},user
    assert retry["reason"]=="retry" and retry["state"]=={"n":3},retry
    assert retry["previous"]==["fixture","large","high"] and not retry["containsError"],retry
    failed=retry["failed"]
    assert (failed["model"],failed["level"],failed["stop"])==("small","off","error"),failed
    assert "503 fixture unavailable" in failed["error"],failed

    # A physical CLI override on a resumed router becomes the new saved selection.
    override_session=root/"override.jsonl"
    override_session.write_bytes(session.read_bytes())
    session=override_session
    routes_before_override=len(records("routes"))
    overridden=prompt("use the physical override", "--model","fixture/small")
    assert overridden["model"]=="small" and overridden["provider"]=="fixture",overridden
    restored=rpc("get_state")["model"]
    assert (restored["provider"],restored["id"])==("fixture","small"),restored
    continued=prompt("continue with physical selection")
    assert (continued["model"],continued["provider"])==("small","fixture"),continued
    assert len(records("routes"))==routes_before_override
    changes=[e for e in records("override.jsonl") if e["type"]=="model_change"]
    assert (changes[-1]["provider"],changes[-1]["modelId"])==("fixture","small"),changes

    # The previous model can fit the conversation while the next route cannot.
    session=root/"lifecycle.jsonl"
    (agent/"settings.json").write_text(json.dumps({
        "retry":{"enabled":False},
        "compaction":{"enabled":True,"keepRecentTokens":12,"reserveTokens":4000}
    }))
    start=len(records("routes"))
    before=len(records("physical-requests"))
    answer=prompt("new material " * 150)
    routed=records("routes")[start:]
    sent=records("physical-requests")[before:]
    assert routed[0]["reason"] == "user" and routed[0]["state"] == {"n":4},routed
    assert routed[1]["reason"] == "direct" and "state" not in routed[1],routed
    assert sum(r["reason"] == "user" for r in routed) == 1,routed
    assert sent[0]["model"] == answer["model"] == "small",(sent,answer)
    assert "conversation to summarize" in json.dumps(sent[0]["messages"]),sent[0]
