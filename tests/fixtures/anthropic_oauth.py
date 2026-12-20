"""Claude subscription browser and copy-code grants with synthetic Messages traffic."""
from pty_helpers import drain_wait

import base64
import hashlib
import json
import os
from pathlib import Path
import pty
import re
import select
import subprocess
import sys
import tempfile
import time
from urllib.parse import parse_qs, urlsplit

if sys.argv[1]=="curl":
    root=Path(os.environ["HOME"]);cfg=sys.stdin.read()
    fields=dict(l.split(" = ",1) for l in cfg.splitlines() if " = " in l)
    args=sys.argv[2:]
    assert all(not any(t in a for t in ("fixture-grant","sk-ant-oat","fixture-refresh")) for a in args)
    body=json.loads(json.loads(fields["data-binary"]))
    if "url" in fields:
        assert json.loads(fields["url"])=="https://platform.claude.com/v1/oauth/token"
        assert body["client_id"]=="9d1c250a-e61b-44d9-88ed-5944d1962f5e"
        if body["grant_type"]=="authorization_code":
            code=body["code"];assert code=="fixture-grant"
            assert body["state"]!=body["code_verifier"]
            assert body["state"]==(root/"state").read_text()
            assert body["redirect_uri"]==(root/"redirect").read_text()
            assert base64.urlsafe_b64encode(hashlib.sha256(body["code_verifier"].encode()).digest()).decode().rstrip("=")==(root/"challenge").read_text()
            suffix="login"
        else:
            assert body==dict(grant_type="refresh_token",refresh_token="fixture-refresh-login",client_id=body["client_id"])
            suffix="rotated"
        print(json.dumps(dict(access_token="sk-ant-oat-fixture-"+suffix,refresh_token="fixture-refresh-"+suffix,expires_in=3600)))
        print("200",end="");sys.exit()
    assert "Authorization: Bearer sk-ant-oat-fixture-rotated" in cfg and "x-api-key:" not in cfg.lower()
    assert "user-agent: claude-cli/2.1.280" in cfg.lower() and "x-app: cli" in cfg
    assert "anthropic-beta: claude-code-20250219,oauth-2025-04-20" in cfg and "x-session-affinity:" not in cfg.lower()
    assert body["system"][0]["text"]=="You are Claude Code, Anthropic's official CLI for Claude."
    assert "cache_control" in body["system"][0] and len(body["system"])>=2
    assert any(t["name"]=="Read" for t in body["tools"])
    second=(root/"called").exists()
    if second:
        assert any(b["type"]=="tool_use" and b["name"]=="Read" for m in body["messages"] for b in m["content"])
        assert any(b["type"]=="tool_result" and "fixture tool file" in str(b["content"]) for m in body["messages"] for b in m["content"])
    (root/"called").touch()
    block={"type":"text","text":""} if second else {"type":"tool_use","id":"call-fixture","name":"Read","input":{}}
    delta={"type":"text_delta","text":"subscription request complete"} if second else {"type":"input_json_delta","partial_json":json.dumps({"path":"local.txt"})}
    packets=[
        {"type":"message_start","message":{"id":"msg-test","role":"assistant","content":[],"usage":{"input_tokens":4}}},
        {"type":"content_block_start","index":0,"content_block":block},
        {"type":"content_block_delta","index":0,"delta":delta},
        {"type":"content_block_stop","index":0},
        {"type":"message_delta","delta":{"stop_reason":"end_turn" if second else "tool_use"},"usage":{"output_tokens":1}},
        {"type":"message_stop"}]
    for p in packets:print("event:",p["type"]);print("data:",json.dumps(p),"\n")
    sys.exit()

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp);env=dict(HOME=tmp,PI_CODING_AGENT_DIR=tmp,PATH=tmp+":/bin:/usr/bin",TERM="xterm")
    (root/"local.txt").write_text("fixture tool file")
    curl=root/"curl";curl.write_text(f'#!/bin/sh\nexec "{sys.executable}" "{Path(__file__).resolve()}" curl "$@" 2>>"{root}/errors"\n');curl.chmod(0o700)
    for app in ("open","xdg-open"):
        f=root/app;f.write_text("#!/bin/sh\nexit 0\n");f.chmod(0o700)
    master,slave=pty.openpty()
    proc=subprocess.Popen([sys.argv[1],"--offline","--tui-mode","regular","--no-session"],cwd=root,env=env,stdin=slave,stdout=slave,stderr=slave);os.close(slave)
    buf=bytearray()
    def expect(s):
        m=s.encode();deadline=time.monotonic()+120
        while m not in buf:
            assert select.select([master],[],[],max(0,deadline-time.monotonic()))[0],(s,bytes(buf[-1500:]),(root/"errors").read_text() if (root/"errors").exists() else "")
            buf.extend(os.read(master,32768))
        i=buf.index(m)+len(m);v=bytes(buf[:i]);del buf[:i];return v
    def send(s):os.write(master,s.encode()+b"\r")
    try:
        expect("\x1b[7m \x1b[0m")
        for mode in ("invalid","browser","copy"):
            send("/login anthropic\t");expect("Sign in with an account");send("");expect("Select Anthropic login method")
            if mode=="copy":os.write(master,b"\x1b[B")
            send("");screen=expect("Tab copies the full URL")
            raw=re.search(rb"https://claude\.ai/oauth/authorize\?[^\s\x1b]+",screen)[0].decode()
            fields=parse_qs(urlsplit(raw).query)
            assert fields["scope"]==["org:create_api_key user:profile user:inference user:sessions:claude_code user:mcp_servers user:file_upload"]
            assert fields["code_challenge_method"]==["S256"]
            redirect=fields["redirect_uri"][0]
            assert redirect==("https://platform.claude.com/oauth/code/callback" if mode=="copy" else "http://localhost:53692/callback")
            (root/"challenge").write_text(fields["code_challenge"][0]);(root/"redirect").write_text(redirect);(root/"state").write_text(fields["state"][0])
            if mode=="invalid":
                send("fixture-grant#wrong-state");expect("Wrong login")
                os.write(master,b"\x1b");expect("\x1b[7m \x1b[0m")
                assert (root/"auth.json").read_bytes() == b"{}"
                continue
            else:
                state=fields["state"][0]
                send("fixture-grant#"+state if mode=="copy" else redirect+"?code=fixture-grant&state="+state)
                expect("Logged in to Anthropic")
                rec=json.loads((root/"auth.json").read_text())["anthropic"]
                assert rec["refresh"]=="fixture-refresh-login" and abs(rec["expires"]/1000-time.time()-3300)<45
            expect("\x1b[7m \x1b[0m")
        send("/quit");assert drain_wait(proc, 30, master) == 0
    finally:proc.kill();proc.wait();os.close(master)
    def run(args):return subprocess.run([sys.argv[1],*args],cwd=root,env=env,capture_output=True,timeout=120)
    records=json.loads((root/"auth.json").read_text())
    records["anthropic"]["expires"]=0
    (root/"auth.json").write_text(json.dumps(records))
    key=run(["auth","print-bearer-token","--provider","anthropic","--min-expiry","30m"])
    assert key.returncode==0 and key.stdout.strip()==b"sk-ant-oat-fixture-rotated",key.stderr
    msg=run(["--offline","--no-session","--provider","anthropic","--model","claude-sonnet-4-6","--tools","read","--print","read local.txt"])
    assert msg.returncode==0 and b"subscription request complete" in msg.stdout,(msg.stderr,(root/"errors").read_text())
