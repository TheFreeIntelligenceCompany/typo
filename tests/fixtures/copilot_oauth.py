"""Device grant, model policy, and token refresh with synthetic GitHub endpoints."""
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
from urllib.parse import parse_qs, urlsplit

def serve():
    cfg = sys.stdin.read()
    args = sys.argv[2:]
    assert all("device-fixture" not in a and "github-secret" not in a and "tid=" not in a for a in args)
    fields = dict(l.split(" = ", 1) for l in cfg.splitlines() if " = " in l)
    url = urlsplit(json.loads(fields["url"]))
    path = url.path
    root = Path(os.environ["HOME"])
    marker = root/"queries"
    status = 200
    retry = None
    assert "User-Agent: GitHubCopilotChat/0.35.0" in cfg
    if path.startswith("/login/"):
        assert url.hostname=="company.test"
        form = parse_qs(json.loads(fields["data-binary"]))
        assert form.pop("client_id")==["Iv1.b507a08c87ecfe98"]
        if path=="/login/device/code":
            assert form=={"scope":["read:user"]}
            reply=dict(user_code="ABCD-EFGH",device_code="device-fixture",verification_uri="https://company.test/consent",expires_in=120,interval=1)
            if (root/"unsafe").exists():reply["verification_uri"]="file:///bad"
        else:
            assert path=="/login/oauth/access_token"
            assert form==dict(grant_type=["urn:ietf:params:oauth:grant-type:device_code"],device_code=["device-fixture"])
            n=marker.read_text().count(path) if marker.exists() else 0
            reply=[{"error":"authorization_pending"},{"error":"slow_down","interval":1},{"access_token":"github-secret"}][n]
    else:
        for h in ["Editor-Version: vscode/1.107.0","Editor-Plugin-Version: copilot-chat/0.35.0","Copilot-Integration-Id: vscode-chat"]:assert h in cfg
        if path=="/copilot_internal/v2/token":
            assert url.hostname=="api.company.test" and "Bearer github-secret" in cfg
            host="individual.githubcopilot.com" if not (root/"fresh").exists() else "business.githubcopilot.com"
            reply=dict(token="tid=id;proxy-ep=proxy."+host+";u=abc",expires_at=int(time.time())+3600)
        elif path=="/models":
            assert url.hostname in ("api.individual.githubcopilot.com","api.business.githubcopilot.com")
            assert "X-GitHub-Api-Version: 2026-06-01" in cfg and "Bearer tid=id;" in cfg
            if "/models\n" not in marker.read_text():status,retry,reply=429,"0",{}
            elif (root/"reject-refresh").exists():status,retry,reply=429,"0",{"error":"fixture busy"}
            elif (root/"fresh").exists():
                reply={"data":[{"id":"gpt-4o","model_picker_enabled":True},{"id":"other","policy":{"state":"enabled"}}]}
            else:
                reply={"data":[{"id":"gpt-4o","policy":{"state":"enabled"}},{"id":"claude-fable-5","policy":{"state":"unconfigured"}},
                    {"id":"embedding","policy":{"state":"enabled"},"capabilities":{"supports":{"tool_calls":False}}},
                    {"id":"unknown","policy":{"state":"unconfigured"}}]}
        else:
            assert path=="/models/claude-fable-5/policy",path
            assert not (root/"fresh").exists()
            assert json.loads(json.loads(fields["data-binary"]))=={"state":"enabled"}
            assert "openai-intent: chat-policy" in cfg and "x-interaction-type: chat-policy" in cfg
            reply={}
    with marker.open("a") as f:print(path,file=f)
    print("HTTP/1.1",status,"OK\r")
    if retry is not None:print("Retry-After:",retry+"\r")
    print("\r")
    print(json.dumps(reply));print(status,end="")

if sys.argv[1]=="curl":
    serve()
    sys.exit()

with tempfile.TemporaryDirectory() as directory:
    root=Path(directory)
    curl=root/"curl"
    curl.write_text(f'#!/bin/sh\nexec "{sys.executable}" "{Path(__file__).resolve()}" curl "$@" 2>>"{root}/errors"\n')
    curl.chmod(0o700)
    env=dict(SSH_CONNECTION="test", HOME=directory,PI_CODING_AGENT_DIR=directory,PATH=directory+":/bin:/usr/bin",TERM="xterm")
    master,slave=pty.openpty()
    proc=subprocess.Popen([sys.argv[1],"--offline","--tui-mode","regular","--no-session"],cwd=root,env=env,stdin=slave,stdout=slave,stderr=slave)
    os.close(slave)
    buf=bytearray()
    def expect(s):
        marker=s.encode();deadline=time.monotonic()+50
        while marker not in buf:
            assert select.select([master],[],[],max(0,deadline-time.monotonic()))[0],(s,bytes(buf[-1000:]),(root/"errors").read_text() if (root/"errors").exists() else "")
            buf.extend(os.read(master,32768))
        del buf[:buf.index(marker)+len(marker)]
    def send(s):os.write(master,s.encode()+b"\r")
    def login():
        send("/login github-copilot\t");expect("Sign in with an account");send("")
        expect("GitHub address");send("https://company.test/path")
    try:
        expect("\x1b[7m \x1b[0m")
        (root/"unsafe").touch();login();expect("Untrusted verification_uri");expect("\x1b[7m \x1b[0m")
        (root/"unsafe").unlink();login();expect("ABCD-EFGH");os.write(master,b"\x1b");expect("Use an API key");os.write(master,b"\x1b")
        expect("\x1b[7m \x1b[0m");assert (root/"auth.json").read_bytes() == b"{}"
        login();expect("ABCD-EFGH");expect("Enabling models");expect("Signed in to GitHub Copilot");expect("\x1b[7m \x1b[0m")
        stored=json.loads((root/"auth.json").read_text())["github-copilot"]
        assert stored["refresh"]=="github-secret" and stored["enterpriseUrl"]=="company.test"
        assert stored["availableModelIds"]==["gpt-4o","claude-fable-5"],stored
        assert abs(stored["expires"]/1000-time.time()-3300)<40
        send("/quit");assert drain_wait(proc, 15, master) == 0
        (root/"fresh").touch()
        (root/"reject-refresh").touch()
        records=json.loads((root/"auth.json").read_text())
        records["github-copilot"]["expires"]=0
        (root/"auth.json").write_text(json.dumps(records))
        previous=(root/"auth.json").read_bytes()
        count=(root/"queries").read_text().splitlines().count("/models")
        failed=subprocess.run([sys.argv[1],"auth","print-bearer-token","--provider","github-copilot","--min-expiry","30m"],cwd=root,env=env,capture_output=True,timeout=50)
        assert failed.returncode!=0 and b"Failed to resolve credential" in failed.stderr,failed
        assert (root/"auth.json").read_bytes()==previous
        assert (root/"queries").read_text().splitlines().count("/models")==count+1
        (root/"reject-refresh").unlink()
        result=subprocess.run([sys.argv[1],"auth","print-bearer-token","--provider","github-copilot","--min-expiry","30m"],cwd=root,env=env,capture_output=True,timeout=50)
        assert result.returncode==0 and result.stdout.strip()==b"tid=id;proxy-ep=proxy.business.githubcopilot.com;u=abc",result.stderr
        stored=json.loads((root/"auth.json").read_text())["github-copilot"]
        assert stored["availableModelIds"]==["gpt-4o"] and stored["enterpriseUrl"]=="company.test",stored
    finally:
        proc.kill();proc.wait();os.close(master)
