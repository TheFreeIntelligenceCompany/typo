"""Loopback and pasted-code login on TCP-capable hosts, plus permanent-key CLI resolution."""
from pty_helpers import drain_wait

import base64
import hashlib
import json
import os
from pathlib import Path
import pty
import re
import select
import socket
import subprocess
import sys
import tempfile
import time
from urllib.parse import parse_qs, urlsplit
from http.client import HTTPConnection

if sys.argv[1]=="curl":
    cfg=sys.stdin.read();root=Path(os.environ["HOME"])
    assert "grant-fixture" not in " ".join(sys.argv[2:])
    data=json.loads(json.loads(next(l for l in cfg.splitlines() if l.startswith("data-binary = ")).split(" = ",1)[1]))
    assert data["code"]=="grant-fixture" and data["code_challenge_method"]=="S256"
    assert base64.urlsafe_b64encode(hashlib.sha256(data["code_verifier"].encode()).digest()).decode().rstrip("=")==(root/"challenge").read_text()
    assert 'url = "https://openrouter.ai/api/v1/auth/keys"' in cfg
    print('{"key":"issued-fixture-key"}\n200',end="")
    sys.exit()

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp);env=dict(PI_CODING_AGENT_DIR=tmp,HOME=tmp,PATH=tmp+":/bin:/usr/bin")
    curl=root/"curl"
    curl.write_text(f'#!/bin/sh\nexec "{sys.executable}" "{Path(__file__).resolve()}" curl "$@" 2>>"{root}/errors"\n')
    curl.chmod(0o700)
    for opener in ["open","xdg-open"]:
        f=root/opener;f.write_text("#!/bin/sh\nexit 0\n");f.chmod(0o700)
    auth=root/"auth.json"
    record={"type":"oauth","access":"issued-fixture-key","refresh":"","expires":9007199254740991}
    can_bind=True
    with socket.socket() as probe:
        try:probe.bind(("127.0.0.1",0))
        except PermissionError:can_bind=False
    if can_bind:
        master,slave=pty.openpty()
        proc=subprocess.Popen([sys.argv[1],"--offline","--tui-mode","regular","--no-session"],cwd=root,env=env,stdin=slave,stdout=slave,stderr=slave)
        os.close(slave);buf=bytearray()
        def expect(text):
            marker=text.encode();deadline=time.monotonic()+50
            while marker not in buf:
                assert select.select([master],[],[],max(0,deadline-time.monotonic()))[0],(text,bytes(buf[-1200:]))
                buf.extend(os.read(master,32768))
            idx=buf.index(marker)+len(marker);out=bytes(buf[:idx]);del buf[:idx];return out
        def send(s):os.write(master,s.encode()+b"\r")
        try:
            expect("\x1b[7m \x1b[0m")
            for mode in ("callback","manual"):
                send("/login openrouter\t");expect("Sign in with an account");send("")
                screen=expect("Tab copy link")
                url=re.search(rb"https://openrouter\.ai/auth\?[^\s\x1b]+",screen)[0].decode()
                params=parse_qs(urlsplit(url).query);redirect=urlsplit(params["callback_url"][0])
                (root/"challenge").write_text(params["code_challenge"][0])
                if mode=="callback":
                    for path,status in [("/other",404),(redirect.path,400),(redirect.path+"?code=grant-fixture",200)]:
                        conn=HTTPConnection(redirect.hostname,redirect.port,timeout=10)
                        if path == "/other":
                            # Browsers may open a connection before sending the request.
                            conn.connect()
                            time.sleep(0.08)
                        conn.request("GET",path)
                        # Keep reading the terminal, as a real one does, or a full pty stalls the reply.
                        while not select.select([conn.sock],[],[],0)[0]:
                            if select.select([master],[],[],0.05)[0]:buf.extend(os.read(master,32768))
                        res=conn.getresponse();assert res.status==status;res.read();conn.close()
                else:send(params["callback_url"][0]+"?code=grant-fixture")
                expect("Signed in to OpenRouter");expect("\x1b[7m \x1b[0m")
                assert json.loads(auth.read_text())["openrouter"]==record
            send("/quit");assert drain_wait(proc, 10, master) == 0
        finally:
            proc.kill();proc.wait();os.close(master)
    else:
        auth.write_text(json.dumps({"openrouter":record}))
    out=subprocess.run([sys.argv[1],"auth","print-bearer-token","--provider","openrouter","--min-expiry","70m"],cwd=root,env=env,capture_output=True,timeout=120)
    assert out.returncode==0 and out.stdout.strip()==b"issued-fixture-key",out.stderr
