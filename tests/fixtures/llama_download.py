"""Exercise GGUF search, selection, download progress and cancellation through /llama."""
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
    root = Path(tmp)
    (root / "hf-token").write_text("  hf-fixture\n")
    env = dict(PATH=tmp + ":/usr/bin:/bin", HOME=tmp, PI_CODING_AGENT_DIR=tmp,
               HF_TOKEN_PATH=str(root / "hf-token"), LLAMA_BASE_URL="https://router.fixture",
               LLAMA_API_KEY="router-fixture-key")
    curl = root / "curl"
    curl.write_text("#!" + sys.executable + "\n" + r'''import json,sys,time
from pathlib import Path
from urllib.parse import urlsplit,parse_qs
args=sys.argv[1:]
assert not any("hf-fixture" in arg or "router-fixture-key" in arg for arg in args)
cfg=sys.stdin.read()
def field(name):
    return next((json.loads(l.split(" = ",1)[1]) for l in cfg.splitlines() if l.startswith(name+" = ")),None)
url=urlsplit(args[args.index("--url")+1] if "--url" in args else field("url"))
qs=parse_qs(url.query)
status=200
if url.hostname=="huggingface.co":
    assert "Authorization: Bearer hf-fixture" in cfg and "router-fixture-key" not in cfg
    if url.path=="/api/models":
        assert qs==dict(search=[qs["search"][0]],filter=["gguf"],sort=["downloads"],direction=["-1"],limit=["20"])
        if qs["search"]==["rate"]:
            status=429
            print("HTTP/1.1 429 Too Many Requests\r\nRetry-After: 9\r\n\r",flush=True)
            data={"error":"slow down"}
        else:
            assert qs["search"]==["Otter"],qs
            with open("searches","a") as f:print("Otter",file=f)
            data=[{"id":"lab/Otter-GGUF","downloads":42}]
    else:
        assert url.path=="/api/models/lab/Otter-GGUF" and qs=={"blobs":["true"]},url
        data={"id":"lab/Otter-GGUF","gated":"manual","siblings":[
            {"rfilename":"model-Q4_K_M-00001-of-00002.gguf","size":1000},
            {"rfilename":"model-Q4_K_M-00002-of-00002.gguf","size":1048}]}
    if status==200: print("HTTP/1.1 200 OK\r\n\r",flush=True)
elif url.hostname=="router.fixture":
    assert "Authorization: Bearer router-fixture-key" in cfg and "hf-fixture" not in cfg
    state=Path("active-download")
    if url.path=="/models/sse":
        deadline=time.monotonic()+10
        while not state.exists() and time.monotonic()<deadline:time.sleep(.02)
        id=state.read_text()
        print("data: "+json.dumps({"event":"download_progress","model":id,"data":{"progress":{"f":{"done":256,"total":1024}}}})+"\n",flush=True)
        if Path("fail").exists():
            print("data: "+json.dumps({"event":"download_failed","model":id,"data":{"error":{"message":"fixture disk full"}}})+"\n",flush=True)
        time.sleep(15)
        sys.exit()
    elif url.path=="/props":data={"models_autoload":True}
    elif url.path=="/models" and field("data-binary"):
        id=json.loads(field("data-binary"))["model"]
        tmp=state.with_suffix(".tmp");tmp.write_text(id);tmp.replace(state)
        with open("actions","a") as f:print("download",id,file=f)
        data={}
    elif url.path=="/models/unload":
        id=json.loads(field("data-binary"))["model"]
        with open("actions","a") as f:print("cancel",id,file=f)
        state.unlink();data={}
    elif url.path=="/models":
        data={"data":[]}
        if state.exists():
            data["data"].append({"id":state.read_text(),"source":"cache","status":{"value":"unloaded" if Path("complete").exists() else "downloading"}})
    else:raise AssertionError(url)
else:raise AssertionError(url)
print(json.dumps(data));print(status,end="")
''')
    curl.chmod(0o700)
    master, slave = pty.openpty()
    proc = subprocess.Popen([sys.argv[1], "--offline", "--tui-mode", "regular", "--no-session"],
                            cwd=root, env=env, stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)
    buf = bytearray()
    def expect(text):
        marker = text.encode()
        deadline = time.monotonic() + 45
        while marker not in buf:
            assert select.select([master], [], [], max(0,deadline-time.monotonic()))[0], (text,bytes(buf[-1500:]))
            buf.extend(os.read(master, 32768))
        del buf[:buf.index(marker)+len(marker)]
    def send(keys):
        os.write(master, keys)
    try:
        expect("\x1b[7m \x1b[0m")
        send(b"/llama\r");expect("Download model")
        send(b"\r");expect("Type at least 2 characters")
        send(b"rate");expect("retry in 9s")
        send(b"\x7f"*4+b"Otter");expect("42 downloads")
        send(b"\r");expect("Manual approval is required")
        send(b"\r");expect("2.00 KiB");expect("recommended")
        send(b"\r");expect("25%")
        (root/"complete").touch()
        expect("Downloaded lab/Otter-GGUF:Q4_K_M")
        expect("Download model")
        (root/"complete").unlink();(root/"active-download").unlink()
        send(b"\x1b[B\r");expect("Type at least 2 characters")
        send(b"Otter");expect("42 downloads")
        assert (root/"searches").read_text().splitlines()==["Otter"]
        send(b"\x7f"*5+b"lab/Otter-GGUF:F16\r");expect("Manual approval is required")
        send(b"\r");expect("25%")
        send(b"\x1b");expect("Stop download?")
        time.sleep(0.55)  # An Enter in the first half second is not an answer.
        send(b"\r");expect("Download model")
        assert (root/"actions").read_text().splitlines()==[
            "download lab/Otter-GGUF:Q4_K_M","download lab/Otter-GGUF:F16","cancel lab/Otter-GGUF:F16"]
        (root/"fail").touch()
        send(b"\r");expect("Type at least 2 characters")
        send(b"lab/Otter-GGUF:F32\r");expect("Manual approval is required")
        send(b"\r");expect("fixture disk full");expect("Download model")
        send(b"\x1b");expect("\x1b[7m \x1b[0m")
        send(b"/quit\r");assert drain_wait(proc, 10, master) == 0
    finally:
        proc.kill();proc.wait();os.close(master)
