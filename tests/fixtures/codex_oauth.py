"""Real terminal browser/device login and token rotation using a local curl fixture."""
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

if len(sys.argv) > 1 and sys.argv[1] == "curl":
    root = Path.cwd()
    raw = sys.stdin.read()
    args = sys.argv[2:]
    lines = dict(line.split(" = ",1) for line in raw.splitlines() if " = " in line)
    data = json.loads(lines["data-binary"])
    assert all("refresh-fixture" not in arg and "grant-code" not in arg for arg in args)
    if "url" in lines:
        url = json.loads(lines["url"])
        status = 200
        if url.endswith("/deviceauth/usercode"):
            assert json.loads(data) == {"client_id":"app_EMoamEEZ73f0CkXaXp7hrann"}
            reply = {"device_auth_id":"device-fixture", "user_code":"ABCD-TEST", "interval":"0"}
        elif url.endswith("/deviceauth/token"):
            assert json.loads(data) == {"device_auth_id":"device-fixture","user_code":"ABCD-TEST"}
            if (root/"pending").exists() and not (root/"block-device").exists():
                reply = {"authorization_code":"device-grant-code","code_verifier":"device-verifier"}
            else:
                (root/"pending").touch()
                status, reply = 403, {"error":"pending"}
        elif url.endswith("/oauth/token"):
            form = parse_qs(data)
            assert form["client_id"] == ["app_EMoamEEZ73f0CkXaXp7hrann"]
            if form["grant_type"] == ["refresh_token"]:
                assert form["refresh_token"] == ["refresh-fixture-device"]
                label = "refreshed"
            elif form["redirect_uri"] == ["http://localhost:1455/auth/callback"]:
                assert form["code"] == ["browser-grant-code"]
                query = parse_qs(urlsplit((root/"browser-url").read_text()).query)
                assert query["code_challenge_method"] == ["S256"]
                digest = hashlib.sha256(form["code_verifier"][0].encode()).digest()
                assert query["code_challenge"] == [base64.urlsafe_b64encode(digest).decode().rstrip("=")]
                label = "browser"
            else:
                assert form["redirect_uri"] == ["https://auth.openai.com/deviceauth/callback"]
                assert form["code"] == ["device-grant-code"] and form["code_verifier"] == ["device-verifier"]
                label = "device"
            payload = {"https://api.openai.com/auth":{"chatgpt_account_id":"account-"+label}}
            access = "header."+base64.urlsafe_b64encode(json.dumps(payload).encode()).decode().rstrip("=")+".signature"
            reply = {"access_token":access, "refresh_token":"refresh-fixture-"+label,"expires_in":3600}
        else:
            raise AssertionError(url)
        print(json.dumps(reply),status,sep="\n",end="")
    else:
        assert "chatgpt-account-id: account-refreshed" in raw
        (root/"model-request").touch()
        print('data: {"type":"response.completed","response":{"status":"completed","id":"r","usage":{"input_tokens":1,"output_tokens":0}}}\n')
    sys.exit(0)

with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    (root/"settings.json").write_text(json.dumps({"transport":"sse"}))
    # Write the fake curl as a separate invocation of this fixture.
    script = Path(__file__).resolve()
    curl = root/"curl"
    curl.write_text("#!/bin/sh\nexec \""+sys.executable+"\" \""+str(script)+"\" curl \"$@\" 2>>fixture-error\n")
    curl.chmod(0o700)
    for name in ["open","xdg-open"]:
        opener=root/name
        opener.write_text("#!/bin/sh\nexit 0\n")
        opener.chmod(0o700)
    env={"HOME":folder,"PI_CODING_AGENT_DIR":folder,"PATH":folder+":/bin:/usr/bin","TERM":"xterm","PYTHONDONTWRITEBYTECODE":"1"}
    master, slave=pty.openpty()
    proc=subprocess.Popen([sys.argv[1],"--no-session","--tui-mode","regular"],cwd=root,env=env,stdin=slave,stdout=slave,stderr=slave)
    os.close(slave)
    pending=bytearray()
    def expect(needle):
        deadline=time.monotonic()+30
        while needle not in pending:
            assert select.select([master],[],[],max(0,deadline-time.monotonic()))[0], (needle,pending[-350:], (root/"fixture-error").read_text() if (root/"fixture-error").exists() else "")
            pending.extend(os.read(master,32768))
        end=pending.index(needle)+len(needle)
        seen=bytes(pending[:end])
        del pending[:end]
        return seen
    def send(text):
        os.write(master,text.encode()+b"\r")
    try:
        expect(b"\x1b[7m \x1b[0m")
        send("/login openai-codex\t")
        expect(b"In this computer's browser")
        send("")
        expect(b"Tab copy link")
        send("bad#wrong-state")
        expect(b"Wrong login")
        os.write(master,b"\x1b")
        expect(b"\x1b[7m \x1b[0m")
        assert (root/"auth.json").read_bytes() == b"{}"
        send("/login openai-codex\t")
        expect(b"In this computer's browser")
        send("")
        screen=expect(b"Tab copy link")
        url=re.search(rb"https://auth.openai.com/oauth/authorize[^\r\n\x1b]+",screen).group().decode()
        (root/"browser-url").write_text(url)
        state=parse_qs(urlsplit(url).query)["state"][0]
        send("http://localhost:1455/auth/callback?code=browser-grant-code&state="+state)
        expect(b"Signed in to OpenAI Codex")
        expect(b"\x1b[7m \x1b[0m")
        auth=root/"auth.json"
        record=json.loads(auth.read_text())["openai-codex"]
        assert record["type"]=="oauth" and record["accountId"]=="account-browser"
        (root/"block-device").touch()
        send("/login openai-codex\t")
        expect(b"On another device, with a code")
        send("device")
        expect(b"ABCD-TEST")
        os.write(master,b"\x1b")
        expect(b"\x1b[7m \x1b[0m")
        assert json.loads(auth.read_text())["openai-codex"] == record
        (root/"block-device").unlink()
        send("/login openai-codex\t")
        expect(b"On another device, with a code")
        send("device")
        expect(b"ABCD-TEST")
        expect(b"Signed in to OpenAI Codex")
        expect(b"\x1b[7m \x1b[0m")
        doc=json.loads(auth.read_text())
        assert doc["openai-codex"]["accountId"]=="account-device"
        assert doc["openai-codex"]["expires"]>time.time()*1000
        doc["openai-codex"]["expires"]=0
        auth.write_text(json.dumps(doc))
        send("test refresh")
        deadline = time.monotonic() + 15
        while not (root/"model-request").exists() and time.monotonic() < deadline:
            if select.select([master], [], [], 0.05)[0]:
                pending.extend(os.read(master, 32768))
        assert (root/"model-request").exists()
        expect(b"\x1b[7m \x1b[0m")
        record=json.loads(auth.read_text())["openai-codex"]
        assert record["accountId"]=="account-refreshed" and record["refresh"]=="refresh-fixture-refreshed"
        send("/quit")
        assert drain_wait(proc, 10, master) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
