"""Exercise Kimi subscription consent, retries, and authenticated model traffic."""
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
    raw = sys.stdin.read()
    config = dict(line.split(" = ", 1) for line in raw.splitlines() if " = " in line)
    url = json.loads(config.get("url", '""'))
    if "/v1/config" in " ".join(args):
        print('{"baseUrl":"https://radius.invalid/v1","models":[]}')
        return
    if url.startswith("https://oauth.example.invalid/tenant/api/oauth/"):
        form = parse_qs(json.loads(config["data-binary"]))
        assert not any("fixture-" in arg for arg in args)
        assert form.pop("client_id") == ["17e5f671-d194-4dfb-9706-5516cb48c098"]
        status = 200
        if url.endswith("/device_authorization"):
            assert not form
            reply = dict(user_code="KIMI-123", device_code="fixture-device", interval=1, expires_in=120,
                         verification_uri="https://example.invalid/device",
                         verification_uri_complete="https://example.invalid/device?code=KIMI-123")
            if (root/"bad-uri").exists():
                reply["verification_uri_complete"] = "file:///etc/hosts"
            (root/"started").write_text(str(time.clock_gettime(time.CLOCK_MONOTONIC)))
        elif form.pop("grant_type") == ["refresh_token"]:
            assert form == {"refresh_token": ["fixture-refresh-device"]}
            flag = root/"refresh-attempt"
            if not flag.exists():
                flag.write_text(str(time.clock_gettime(time.CLOCK_MONOTONIC)))
                status, reply = 429, {"error": "busy"}
            else:
                assert time.clock_gettime(time.CLOCK_MONOTONIC)-float(flag.read_text()) >= 1
                reply = dict(access_token="fixture-access-rotated", refresh_token="fixture-refresh-rotated", expires_in=7200)
        else:
            assert form == {"device_code": ["fixture-device"]}
            assert time.clock_gettime(time.CLOCK_MONOTONIC)-float((root/"started").read_text()) >= 1
            count = root/"poll-count"
            n = int(count.read_text()) if count.exists() else 0
            count.write_text(str(n+1))
            if (root/"denied").exists():
                status, reply = 400, {"error":"access_denied"}
            elif n == 0:
                status, reply = 400, {"error":"authorization_pending"}
            elif n == 1:
                status, reply = 400, {"error":"slow_down", "interval":1}
            else:
                reply = dict(access_token="fixture-access-device", refresh_token="fixture-refresh-device", expires_in=3600)
        print(json.dumps(reply),status,sep="\n",end="")
        return
    assert "Authorization: Bearer fixture-access-rotated" in raw
    assert "x-api-key:" not in raw.lower()
    assert all("fixture-access" not in arg for arg in args)
    for event in [
        {"type":"message_start","message":{"id":"r","role":"assistant","content":[],"usage":{"input_tokens":2}}},
        {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}},
        {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Kimi fixture completed"}},
        {"type":"content_block_stop","index":0},
        {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":2}},
        {"type":"message_stop"}
    ]:
        print("event:",event["type"])
        print("data:",json.dumps(event),"\n")


if sys.argv[1] == "curl":
    serve()
    sys.exit(0)

with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    curl = root/"curl"
    curl.write_text(f'#!/bin/sh\nexec "{sys.executable}" "{Path(__file__).resolve()}" curl "$@" 2>>"{root}/errors"\n')
    curl.chmod(0o700)
    env = dict(SSH_CONNECTION="test", HOME=directory, PI_CODING_AGENT_DIR=directory, PATH=directory+":/bin:/usr/bin",TERM="xterm",
               KIMI_CODE_OAUTH_HOST="https://oauth.example.invalid/tenant/", KIMI_OAUTH_HOST="https://unused.invalid")
    master, slave = pty.openpty()
    cmd = [sys.argv[1],"--no-session","--tui-mode","regular"]
    proc = subprocess.Popen(cmd, cwd=root, env=env, stdin=slave,stdout=slave,stderr=slave)
    os.close(slave)
    pending = bytearray()
    def expect(marker):
        deadline = time.monotonic()+35
        while marker not in pending:
            assert select.select([master],[],[],max(0, deadline-time.monotonic()))[0], (
                marker,pending[-1000:],(root/"errors").read_text() if (root/"errors").exists() else "")
            pending.extend(os.read(master,32768))
        del pending[:pending.index(marker)+len(marker)]

    def send(line):
        os.write(master, line.encode()+b"\r")

    def login():
        send("/login kimi-coding\t")
        expect(b"Sign in with an account")
        send("")

    try:
        expect(b"\x1b[7m \x1b[0m")
        (root/"bad-uri").touch()
        login()
        expect(b"Invalid Kimi Code verification URL")
        expect(b"\x1b[7m \x1b[0m")
        (root/"bad-uri").unlink()
        login()
        expect(b"example.invalid/device?code=KIMI-123")
        os.write(master,b"\x1b")
        expect(b"Use an API key")  # Esc goes back one screen
        os.write(master,b"\x1b")
        expect(b"\x1b[7m \x1b[0m")
        assert not (root/"poll-count").exists()
        (root/"denied").touch()
        login()
        expect(b"Kimi Code login was denied.")
        expect(b"\x1b[7m \x1b[0m")
        assert (root/"auth.json").read_bytes() == b"{}"
        (root/"denied").unlink()
        (root/"poll-count").unlink()
        login()
        expect(b"Signed in to")
        expect(b"\x1b[7m \x1b[0m")
        auth = root/"auth.json"
        doc = json.loads(auth.read_text())
        assert doc["kimi-coding"]["refresh"] == "fixture-refresh-device" and (root/"poll-count").read_text() == "3"
        result = subprocess.run([sys.argv[1],"auth","print-bearer-token","--provider","kimi-coding","--min-expiry","70m"],
                                cwd=root, env=env, capture_output=True, timeout=15)
        assert result.returncode == 0 and result.stdout.strip() == b"fixture-access-rotated",result.stderr
        assert json.loads(auth.read_text())["kimi-coding"]["refresh"] == "fixture-refresh-rotated"
        send("exercise model authorization")
        expect(b"Kimi fixture completed")
        expect(b"\x1b[7m \x1b[0m")
        send("/quit")
        assert drain_wait(proc, 10, master) == 0
    finally:
        proc.kill()
        proc.wait()
        os.close(master)
