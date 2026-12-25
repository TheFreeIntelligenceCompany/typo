"""Drive xAI subscription login and a refreshed Responses API request locally."""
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
from urllib.parse import parse_qs


def serve():
    root = Path(os.environ["HOME"])
    args = sys.argv[2:]
    assert all("synthetic-" not in arg for arg in args)
    raw = sys.stdin.read()
    lines = dict(line.split(" = ", 1) for line in raw.splitlines() if " = " in line)
    url = json.loads(lines.get("url", '""'))
    if not url.startswith("https://auth.x.ai/"):
        assert "https://api.x.ai/v1/responses" in args
        assert "Authorization: Bearer synthetic-refreshed" in raw
        (root/"inferred").touch()
        print('data: {"type":"response.completed","response":{"status":"completed","id":"r","usage":{"input_tokens":1,"output_tokens":0}}}\n')
        return
    form = parse_qs(json.loads(lines["data-binary"]))
    assert form.pop("client_id") == ["b1a00492-073a-47ea-816f-4c329264a828"]
    status = 200
    if url.endswith("/oauth2/device/code"):
        assert form == {"referrer":["pi"], "scope":["openid profile email offline_access grok-cli:access api:access"]}
        body = dict(device_code="synthetic-device", user_code="TEST-123", interval=1, expires_in=60,
                    verification_uri="https://example.invalid/login", verification_uri_complete="https://example.invalid/login?code=TEST-123")
        if (root/"untrusted").exists():
            body["verification_uri"] = "http://example.invalid/login"
        (root/"start").write_text(str(time.clock_gettime(time.CLOCK_MONOTONIC)))
    elif url.endswith("/oauth2/token") and form["grant_type"] == ["refresh_token"]:
        assert form["refresh_token"] == ["synthetic-refresh"]
        body = dict(access_token="synthetic-refreshed",expires_in=7200)
    else:
        assert url.endswith("/oauth2/token")
        assert form == {"grant_type":["urn:ietf:params:oauth:grant-type:device_code"], "device_code":["synthetic-device"]}
        assert time.clock_gettime(time.CLOCK_MONOTONIC) >= float((root/"start").read_text())+1
        p = root/"polls"
        count = int(p.read_text()) if p.exists() else 0
        p.write_text(str(count+1))
        if (root/"deny").exists():
            status,body=400,{"error":"authorization_denied"}
        elif count == 0:
            status,body=400,{"error":"authorization_pending"}
        elif count == 1:
            status,body=400,{"error":"slow_down","interval":1}
        else:
            body=dict(access_token="synthetic-access",refresh_token="synthetic-refresh")
    print(json.dumps(body),status,sep="\n",end="")


if sys.argv[1] == "curl":
    serve()
    sys.exit()

with tempfile.TemporaryDirectory() as d:
    root=Path(d)
    curl=root/"curl"
    curl.write_text(f'#!/bin/sh\nexec "{sys.executable}" "{Path(__file__).resolve()}" curl "$@" 2>>"{root}/errors"\n')
    curl.chmod(0o700)
    env=dict(SSH_CONNECTION="test", HOME=d,PI_CODING_AGENT_DIR=d,PATH=d+":/usr/bin:/bin",TERM="xterm")
    master,slave=pty.openpty()
    proc=subprocess.Popen([sys.argv[1],"--offline","--no-session","--tui-mode","regular"],
                          stdin=slave,stdout=slave,stderr=slave,cwd=d,env=env)
    os.close(slave)
    buffer=bytearray()
    def expect(needle):
        end=time.monotonic()+60
        while needle not in buffer:
            assert select.select([master],[],[],max(0,end-time.monotonic()))[0],(needle,buffer[-700:],(root/"errors").read_text() if (root/"errors").exists() else "")
            buffer.extend(os.read(master,32768))
        del buffer[:buffer.index(needle)+len(needle)]
    def login():
        os.write(master,b"/login xai\t\r")
        expect(b"Sign in with SuperGrok or X Premium")
        os.write(master,b"\r")
    try:
        expect(b"\x1b[7m \x1b[0m")
        (root/"untrusted").touch()
        login()
        expect(b"Untrusted verification URI")
        expect(b"\x1b[7m \x1b[0m")
        (root/"untrusted").unlink()
        login()
        expect(b"https://example.invalid/login?code=TEST-123")
        os.write(master,b"\x1b")
        expect(b"Use an API key")  # Esc goes back one screen
        os.write(master,b"\x1b")
        expect(b"\x1b[7m \x1b[0m")
        assert not (root/"polls").exists()
        (root/"deny").touch()
        login()
        expect(b"xAI device authorization was denied")
        expect(b"\x1b[7m \x1b[0m")
        assert (root/"auth.json").read_bytes() == b"{}"
        (root/"deny").unlink()
        (root/"polls").unlink()
        before=time.time()
        login()
        expect(b"Signed in to")
        expect(b"\x1b[7m \x1b[0m")
        record=json.loads((root/"auth.json").read_text())["xai"]
        assert record["access"]=="synthetic-access" and record["refresh"]=="synthetic-refresh"
        assert before+3299 < record["expires"]/1000 < time.time()+3301
        assert (root/"polls").read_text()=="3"
        out=subprocess.run([sys.argv[1],"auth","print-bearer-token","--provider","xai","--min-expiry","70m"],
                           env=env,cwd=d,capture_output=True,timeout=60)
        assert out.returncode==0 and out.stdout.strip()==b"synthetic-refreshed",out.stderr
        record=json.loads((root/"auth.json").read_text())["xai"]
        assert record["refresh"]=="synthetic-refresh" and record["access"]=="synthetic-refreshed"
        os.write(master,b"exercise OAuth model inference\r")
        end=time.monotonic()+60
        while not (root/"inferred").exists():
            assert time.monotonic()<end,(root/"errors").read_text()
            if select.select([master],[],[],0.05)[0]:buffer.extend(os.read(master,32768))
        expect(b"\x1b[7m \x1b[0m")
        os.write(master,b"/quit\r")
        assert drain_wait(proc, 20, master) == 0
    finally:
        proc.kill()
        proc.wait()
        os.close(master)
