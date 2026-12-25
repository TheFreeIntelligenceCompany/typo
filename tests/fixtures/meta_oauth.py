"""Drive the Meta device flow, key mint, refresh and inference using local curl fixtures."""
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


def mock():
    root = Path(os.environ["HOME"])
    config = sys.stdin.read()
    entries = dict(line.split(" = ", 1) for line in config.splitlines() if " = " in line)
    args = sys.argv[2:]
    if any("/v1/config" in arg for arg in args):
        print('{"baseUrl":"https://radius.invalid/v1","models":[]}')
        return
    url = json.loads(entries["url"]) if "url" in entries else next(arg for arg in args if arg.startswith("https://"))
    data = json.loads(entries["data-binary"])
    assert all("secret-fixture" not in arg for arg in sys.argv)
    status = 200
    if url == "https://auth.meta.com/oidc/device/authorization/":
        assert parse_qs(data) == {"client_id": ["1031625952748946"]}
        reply = dict(device_code="device-secret-fixture", user_code="META-42",
                     verification_uri_complete="javascript:untrusted", verification_uri="https://valid.invalid/device",
                     interval=1, expires_in=90)
        (root/"started").write_text(str(time.clock_gettime(time.CLOCK_MONOTONIC)))
    elif url == "https://auth.meta.com/oidc/device/token/":
        assert parse_qs(data) == dict(client_id=["1031625952748946"], device_code=["device-secret-fixture"],
                                      grant_type=["urn:ietf:params:oauth:grant-type:device_code"])
        assert time.clock_gettime(time.CLOCK_MONOTONIC)-float((root/"started").read_text()) >= 1
        count = root/"polls"
        n = int(count.read_text()) if count.exists() else 0
        count.write_text(str(n+1))
        if n == 0:
            status, reply = 400, {"error": "authorization_pending"}
        elif n == 1:
            status, reply = 400, {"error": "slow_down", "interval": 1}
        else:
            reply = {"access_token": "identity-secret-fixture"}
    elif url == "https://api.meta.ai/muse-code/key":
        assert data == "{}" and "x-api-version: 1.0.0" in config
        assert "Authorization: Bearer identity-secret-fixture" in config
        flag = root/"minted"
        if (root/"denied").exists():
            status, reply = 403, {"detail":"fixture expired"}
        else:
            reply = {"api_key": "rotated-secret-fixture" if flag.exists() else "first-secret-fixture"}
            flag.touch()
    elif url == "https://api.meta.ai/v1/responses":
        assert "Authorization: Bearer rotated-secret-fixture" in config
        assert "identity-secret-fixture" not in config
        (root/"inference").touch()
        for event in [
            {"type":"response.created","response":{"id":"meta-response","model":"muse-spark-1.3"}},
            {"type":"response.completed","response":{"id":"meta-response","status":"completed","output":[]}},
        ]:
            print("data:",json.dumps(event),"\n")
        return
    else:
        raise AssertionError(url)
    print(json.dumps(reply),status,sep="\n",end="")


if sys.argv[1] == "curl":
    mock()
    sys.exit(0)

with tempfile.TemporaryDirectory() as temp:
    d=Path(temp)
    exe = sys.argv[1]
    curl=d/"curl"
    curl.write_text(f'#!/bin/sh\nexec "{sys.executable}" "{Path(__file__).resolve()}" curl "$@" 2>>"{d}/errors"\n')
    curl.chmod(0o700)
    env=dict(SSH_CONNECTION="test", HOME=temp,PI_CODING_AGENT_DIR=temp,PATH=temp+":/bin:/usr/bin",TERM="xterm",PYTHONDONTWRITEBYTECODE="1")
    m,s=pty.openpty()
    p=subprocess.Popen([exe,"--offline","--no-session","--tui-mode","regular"],cwd=d,env=env,stdin=s,stdout=s,stderr=s)
    os.close(s)
    pending=bytearray()
    def expect(marker):
        deadline=time.monotonic()+60
        while marker not in pending:
            assert select.select([m],[],[],max(0,deadline-time.monotonic()))[0],(marker,pending[-1200:])
            pending.extend(os.read(m,32768))
        del pending[:pending.index(marker)+len(marker)]
    def send(line):
        os.write(m,line.encode()+b"\r")
    try:
        expect(b"\x1b[7m \x1b[0m")
        for cancel in [True,False]:
            send("/login meta\t")
            expect(b"Sign in with Meta")
            send("")
            expect(b"META-42")
            if cancel:
                os.write(m,b"\x1b")
                expect(b"Use an API key")  # Esc goes back one screen
                os.write(m,b"\x1b")
                expect(b"\x1b[7m \x1b[0m")
                assert (d/"auth.json").read_bytes() == b"{}" and not (d/"polls").exists()
        expect(b"Enabling Meta Model API access")
        expect(b"Signed in to")
        expect(b"\x1b[7m \x1b[0m")
        (d/"denied").touch()
        send("/login meta\t")
        expect(b"Sign in with Meta")
        send("")
        expect(b"Meta session expired (status 403). Run `/login meta` to sign in again.: fixture expired")
        expect(b"\x1b[7m \x1b[0m")
        (d/"denied").unlink()
        send("/quit")
        assert drain_wait(p, 15, m) == 0
    finally:
        if p.poll() is None: p.kill()
        os.close(m)
    auth=d/"auth.json"
    creds=json.loads(auth.read_text())["meta"]
    assert creds["refresh"]=="identity-secret-fixture" and creds["access"]=="first-secret-fixture"
    assert 23.9*3600 < creds["expires"]/1000-time.time() <= 24*3600
    def run(*args):
        return subprocess.run([exe,*args],env=env,cwd=d,stdin=subprocess.DEVNULL,capture_output=True,timeout=60)
    records=json.loads(auth.read_text())
    records["meta"]["expires"]=0
    auth.write_text(json.dumps(records))
    printed=run("auth","print-bearer-token","--provider","meta","--min-expiry","1h")
    assert printed.returncode==0 and printed.stdout.strip()==b"rotated-secret-fixture",printed.stderr
    assert json.loads(auth.read_text())["meta"]["refresh"]==creds["refresh"]
    inference=run("--offline","--no-session","--provider","meta","--model","muse-spark-1.3","-p","hello")
    assert inference.returncode==0 and (d/"inference").exists(),(inference.stderr,(d/"errors").read_text())
    (d/"denied").touch()
    failed=run("auth","print-bearer-token","--provider","meta","--min-expiry","25h")
    assert failed.returncode!=0 and b"Failed to resolve credential" in failed.stderr,failed.stderr
    assert b"secret-fixture" not in failed.stderr and not failed.stdout
