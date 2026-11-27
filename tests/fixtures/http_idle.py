"""Exercise the provider idle and request deadlines without public network access."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

if sys.argv[1]=="curl":
    mode=os.environ["HTTP_FIXTURE"]
    assert "--max-time" not in sys.argv,sys.argv
    sys.stdin.read()
    Path("began").touch()
    if mode=="headers":
        time.sleep(25)
    if mode=="split":
        os.write(1,b"H");time.sleep(.035);os.write(1,b"TTP/1.1 200 OK\r\n\r\n")
    else:
        os.write(1,b"HTTP/1.1 200 OK\r\n\r\n")
    if mode in ["stall","abort"]:
        os.write(1,b": first bytes");time.sleep(25)
    if mode=="disabled":
        time.sleep(2)
    if mode in ["progress","absolute"]:
        for piece in [b":"]+[b" slow"]*12+[b"\n",b"\n"]:
            os.write(1,piece);time.sleep(.45)
    packet={"choices":[{"index":0,"delta":{"content":"complete fixture"},"finish_reason":"stop"}]}
    print("data: "+json.dumps(packet)+"\n\ndata: [DONE]\n")
    sys.exit()

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    exe=root/"curl";exe.write_text(f'#!/bin/sh\nexec "{sys.executable}" "{Path(__file__).resolve()}" curl "$@"\n');exe.chmod(0o700)
    env=dict(HOME=tmp,PI_CODING_AGENT_DIR=tmp,PATH=tmp+":/usr/bin:/bin")
    def configure(mode,idle,absolute=None,api="openai-completions"):
        env["HTTP_FIXTURE"]=mode
        (root/"began").unlink(missing_ok=True)
        (root/"settings.json").write_text(json.dumps({"retry":{"enabled":False,"provider":{"maxRetries":0,**({"timeoutMs":absolute} if absolute is not None else {})}},"httpIdleTimeoutMs":idle}))
        (root/"models.json").write_text(json.dumps({"providers":{"fixture":{"api":api,"baseUrl":"https://model.invalid/v1","apiKey":"fixture","models":[{"id":"test"}]}}}))
    def cmd(mode):return [sys.argv[1],"--offline","--no-session","--model","fixture/test","--mode",mode]
    def complete(mode,idle,absolute=None,api="openai-completions"):
        configure(mode,idle,absolute,api)
        out=subprocess.run([*cmd("json"),"--print","check"],cwd=root,env=env,capture_output=True,timeout=120)
        events=[json.loads(line) for line in out.stdout.splitlines() if line.startswith(b"{")]
        messages=[p["message"] for p in events if p.get("type")=="message_end" and p["message"].get("role")=="assistant"]
        assert messages,(out.stderr,out.stdout[-1000:])
        return messages[-1]
    for mode,idle,absolute in [("progress","3500.75",4500),("disabled","disabled",None),("split",5000,None)]:
        m=complete(mode,idle,absolute)
        assert m["stopReason"]=="stop" and "complete fixture" in str(m["content"]),(mode,m)
    for mode,api,text in [("stall","openai-completions","idle timeout"),("headers","openai-completions","headers timed out"),("absolute","mistral-conversations","request timed out")]:
        m=complete(mode,3500 if mode=="stall" else 6500,4500,api)
        assert m["stopReason"]=="error" and text in m["errorMessage"],(mode,m)
    configure("abort",15000)
    proc=subprocess.Popen(cmd("rpc"),stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,cwd=root,env=env,text=True)
    try:
        proc.stdin.write('{"type":"prompt","message":"check"}\n');proc.stdin.flush()
        until=time.monotonic()+120
        while not (root/"began").exists():
            assert time.monotonic()<until and proc.poll() is None;time.sleep(.02)
        output,err=proc.communicate('{"type":"abort"}\n',timeout=60)
        messages=[e["message"] for e in map(json.loads,output.splitlines()) if e.get("type")=="message_end" and e["message"].get("role")=="assistant"]
        assert messages[-1]["stopReason"]=="aborted" and "timeout" not in messages[-1].get("errorMessage","").lower(),(messages,err)
    finally:
        proc.kill();proc.wait()
