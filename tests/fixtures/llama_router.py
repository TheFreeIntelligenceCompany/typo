"""Drive the native llama.cpp router through a PTY and verify fresh-process RPC."""
from pty_helpers import drain_wait

import json
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import tempfile
import time

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    env={"HOME":tmp,"PATH":tmp+os.pathsep+"/usr/bin:/bin","PI_CODING_AGENT_DIR":tmp}
    curl=root/"curl"
    curl.write_text("#!"+sys.executable+"\n"+r'''import json,sys,time
from pathlib import Path
from urllib.parse import urlsplit,parse_qs
args=sys.argv[1:]
assert "router-private" not in " ".join(args)
url=urlsplit(args[-1])
config=sys.stdin.read()
assert url.hostname=="router.fixture",url
if url.path.endswith("/models/sse"):
    time.sleep(30)
    sys.exit(0)
assert "Authorization: Bearer router-private" in config,config
endpoint=url.path.removeprefix("/prefix")
with open("requests","a") as f: print(endpoint,url.query,file=f)
statefile=Path("state");state=json.loads(statefile.read_text())
if endpoint=="/models":
    response={"data":[dict(id=id,status={"value":value,"args":["--ctx-size","4096"]},source="preset" if id=="preset" else "cache",meta={"n_ctx":2048,"n_ctx_train":16000} if id=="active" else {},architecture={"input_modalities":["text","image"]}) for id,value in state.items()]}
elif endpoint=="/props":
    if url.query:
        model=parse_qs(url.query)["model"][0];assert state[model]=="loaded" and "autoload=false" in url.query
        response={"chat_template":"{{ enable_thinking }}"}
    else: response={"models_autoload":True}
elif endpoint in ("/models/load","/models/unload"):
    body=next(line for line in config.splitlines() if line.startswith("data-binary = "))
    id=json.loads(json.loads(body.removeprefix("data-binary = ")))["model"]
    if endpoint.endswith("unload"):state[id]="unloaded"
    else:state[id]="loading" if Path("block").exists() and id=="target" else "loaded"
    statefile.write_text(json.dumps(state));response={}
    with open("actions","a") as f:print(endpoint,id,file=f)
elif endpoint=="/v1/chat/completions":
    print("data: " + json.dumps({"choices":[{"delta":{"content":"native router answered"},"finish_reason":"stop"}]}) + "\n");sys.exit(0)
else:raise AssertionError(endpoint)
print(json.dumps(response));print("200",end="")
''')
    curl.chmod(0o700)
    (root/"state").write_text(json.dumps({"active":"loaded","preset":"unloaded","target":"unloaded"}))
    master,slave=pty.openpty()
    proc=subprocess.Popen([sys.argv[1],"--tui-mode","regular","--no-session"],cwd=root,env=env,stdin=slave,stdout=slave,stderr=slave)
    os.close(slave)
    buf=bytearray()
    def expect(text):
        marker=text.encode()
        deadline=time.monotonic()+30
        while marker not in buf:
            assert select.select([master],[],[],max(0,deadline-time.monotonic()))[0],(marker,proc.poll(),buf[-800:])
            buf.extend(os.read(master,32768))
        del buf[:buf.index(marker)+len(marker)]
    def send(keys):os.write(master,keys)
    try:
        expect("\x1b[7m \x1b[0m")
        send(b"/llama\r")
        expect("Configure llama.cpp with /login llama.cpp")
        send(b"/login llama.cpp")
        expect("/login llama.cpp")
        send(b"\t\r")
        expect("llama.cpp server address")
        send(b"https://router.fixture/prefix/v1/?old=1#fragment\r")
        expect("API key (optional)")
        send(b"router-private\r")
        expect("Saved API key for llama.cpp")
        assert json.loads((root/"auth.json").read_text())["llama.cpp"]=={"type":"api_key","key":"router-private","env":{"LLAMA_BASE_URL":"https://router.fixture/prefix"}}
        store=root/"models-store.json"
        rows=json.loads(store.read_text())["llama.cpp"]["models"]
        chat={m["id"]:m for m in rows if m["type"]=="chat"}
        assert set(chat)=={"active","preset"} and chat["active"]["reasoning"] and not chat["preset"]["reasoning"]
        assert chat["active"]["contextWindow"]==2048 and chat["preset"]["contextWindow"]==4096
        assert chat["active"]["input"]==["text","image"] and chat["active"]["baseUrl"].endswith("/prefix/v1")
        send(b"/llama\r")
        expect("llama.cpp models")
        expect("target")
        (root/"block").touch()
        send(b"\x1b[B\x1b[B\r")
        expect("1 model is loaded")
        send(b"\r")
        expect("Loading model")
        send(b"\x1b")
        expect("Stop loading?")
        time.sleep(0.55)  # An Enter in the first half second is not an answer.
        send(b"\r")
        expect("Restoring previously loaded models")
        expect("llama.cpp models")
        state=json.loads((root/"state").read_text())
        assert state["active"]=="loaded" and state["target"]=="unloaded",state
        (root/"block").unlink()
        send(b"\x1b[B\x1b[B\r")
        expect("1 model is loaded")
        send(b"\r")
        expect("Loaded target")
        expect("llama.cpp models")
        send(b"\r")
        expect("Unload model?")
        time.sleep(0.55)  # An Enter in the first half second is not an answer.
        send(b"\r")
        expect("Unloaded target")
        expect("llama.cpp models")
        send(b"\x1b")
        expect("\x1b[7m \x1b[0m")
        send(b"/quit\r");assert drain_wait(proc, 10, master) == 0
    finally:
        proc.kill();proc.wait();os.close(master)
    def rpc(flags,commands):
        out=subprocess.run([sys.argv[1],"--offline","--mode","rpc","--no-session",*flags],env=env,cwd=root,text=True,capture_output=True,
            input="".join(json.dumps(dict(type=k,**v))+"\n" for k,v in commands),timeout=30,check=True)
        return [json.loads(l) for l in out.stdout.splitlines()]
    beforerequests=(root/"requests").read_text()
    result=rpc([], [("get_commands",{}),("get_available_models",{}),("prompt",{"message":"/llama"})])
    assert any(v.get("method")=="notify" and "interactive mode" in v.get("message","") for v in result),result
    assert next(v for v in result if v.get("command")=="prompt")["data"]=={"disposition":"handled"}
    models=next(v for v in result if v.get("command")=="get_available_models")["data"]["models"]
    assert [m["id"] for m in models if m["provider"]=="llama.cpp"]==["preset"]
    disabled=rpc(["--no-extensions"],[("get_commands",{}),("get_available_models",{})])
    assert all(c["name"]!="llama" for c in disabled[0]["data"]["commands"])
    assert all(m["provider"]!="llama.cpp" for m in disabled[1]["data"]["models"])
    assert (root/"requests").read_text()==beforerequests
    output=subprocess.run([sys.argv[1],"--offline","--no-session","--model","llama.cpp/preset","--print","hello"],env=env,cwd=root,text=True,capture_output=True,timeout=30)
    assert output.returncode==0 and "native router answered" in output.stdout,(output.stdout,output.stderr)
    explicit=rpc(["--no-extensions","-e","builtin:llama.cpp"],[("get_commands",{})])
    assert any(c["name"]=="llama" for c in explicit[0]["data"]["commands"]),explicit
    (root/"auth.json").unlink()
    env["LLAMA_BASE_URL"]="https://router.fixture/prefix/v1"
    def key():
        return subprocess.run([sys.argv[1],"auth","print-api-key","--provider","llama.cpp"],cwd=root,env=env,text=True,capture_output=True,timeout=30,check=True).stdout.strip()
    assert key()=="local"
    env["LLAMA_API_KEY"]="fixture-env-secret"
    assert key()=="fixture-env-secret"
