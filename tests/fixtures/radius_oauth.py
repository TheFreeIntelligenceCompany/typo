"""Run Radius account login, cancellation, and refresh through a PTY and fixture gateway."""
from pty_helpers import drain_wait

import base64
import hashlib
import http.client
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
from urllib.parse import parse_qs, urlencode, urlsplit


def gateway():
    root = Path(os.environ["HOME"])
    raw = sys.stdin.read()
    args = sys.argv[2:]
    assert not any("refresh-fixture" in arg or "access-fixture" in arg for arg in args)
    config = dict(line.split(" = ", 1) for line in raw.splitlines() if " = " in line)
    url = json.loads(config.get("url", '""'))
    base = "https://alias.example.invalid" if (root/"alias").exists() else "https://radius.pi.dev"
    status = 200
    if any("/v1/artifacts" in arg for arg in args):
        assert "Authorization: Bearer access-fixture-rotated" in raw
        status, reply = 201, {"artifact": {"canonical_url": "https://example.invalid/share"}}
    elif url.endswith("/v1/config") or any("/v1/config" in arg for arg in args):
        reply = {"models": []}
    elif url == base+"/v1/oauth":
        assert "data-binary" not in config
        (root / "discovery").touch()
        reply = {"authorizationEndpoint": "https://auth.example.invalid/login"}
    else:
        form = parse_qs(json.loads(config["data-binary"]))
        assert form.pop("client_id") == ["pi-gateway"]
        if url == base+"/v1/oauth/device":
            assert form == {"scope": ["gateway offline_access"]}
            reply = dict(device_code="device-fixture", user_code="TRY-123",
                         verification_uri="https://example.invalid/activate", interval=1, expires_in=90)
        else:
            assert url == base+"/v1/oauth/token"
            grant = form.pop("grant_type")[0]
            if grant == "authorization_code":
                query = json.loads((root / "browser-query").read_text())
                assert form["redirect_uri"] == query["redirect_uri"] and form["code"] == ["code-fixture"]
                digest = hashlib.sha256(form["code_verifier"][0].encode()).digest()
                assert query["code_challenge"] == [base64.urlsafe_b64encode(digest).decode().rstrip("=")]
                label = "browser"
            elif grant == "refresh_token":
                assert form == {"refresh_token": ["refresh-fixture-device"]}
                label = "rotated"
            else:
                assert grant == "urn:ietf:params:oauth:grant-type:device_code"
                assert form == {"device_code": ["device-fixture"]}
                label = "device"
            if label == "device" and (root / "deny").exists():
                status, reply = 400, {"error": "access_denied"}
            elif label == "device" and not (root / "pending").exists():
                (root / "pending").touch()
                status, reply = 400, {"error": "authorization_pending"}
            else:
                reply = dict(access_token="access-fixture-"+label, refresh_token="refresh-fixture-"+label,
                             expires_in=3600, scope="gateway offline_access")
    print(json.dumps(reply), status, sep="\n", end="")


if sys.argv[1] == "curl":
    gateway()
    sys.exit(0)

with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    curl = root / "curl"
    curl.write_text(f'#!/bin/sh\nexec "{sys.executable}" "{Path(__file__).resolve()}" curl "$@" 2>>"{root}/errors"\n')
    curl.chmod(0o700)
    for name in ["open", "xdg-open"]:
        script = root / name
        script.write_text("#!/bin/sh\nexit 0\n")
        script.chmod(0o700)
    env = dict(HOME=folder, PI_CODING_AGENT_DIR=folder, PATH=folder+":/bin:/usr/bin",
               TERM="xterm", OPENROUTER_API_KEY="fixture")
    master, slave = pty.openpty()
    proc = subprocess.Popen([sys.argv[1], "--model", "openrouter/openai/gpt-4o-mini", "--tui-mode", "regular"],
                            cwd=root, env=env, stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)
    pending = bytearray()
    def expect(needle):
        deadline = time.monotonic() + 30
        while needle not in pending:
            assert select.select([master], [], [], max(0, deadline-time.monotonic()))[0], (
                needle, pending[-1000:], (root/"errors").read_text() if (root/"errors").exists() else "")
            pending.extend(os.read(master, 32768))
        end = pending.index(needle) + len(needle)
        seen = bytes(pending[:end])
        del pending[:end]
        return seen

    def send(line):
        os.write(master, line.encode()+b"\r")

    def login(method, provider="radius", name="Radius"):
        send("/login "+provider+"\t")
        expect(b"Sign in with an account")
        send("")
        expect(("Sign in to "+name).encode())
        send(method)

    try:
        expect(b"\x1b[7m \x1b[0m")
        login("browser")
        with socket.socket() as probe:
            try:
                probe.bind(("127.0.0.1", 0))
                loopback = True
            except PermissionError:
                loopback = False
        if loopback:
            screen = expect(b"Tab copy link")
            browser = re.search(rb"https://auth.example.invalid/login[^\r\n\x1b]+", screen).group().decode()
            query = parse_qs(urlsplit(browser).query)
            assert query["handoff"] == ["url"] and query["client_id"] == ["pi-gateway"]
            assert query["scope"] == ["gateway offline_access"] and query["code_challenge_method"] == ["S256"]
            assert query["redirect_uri"] == ["http://127.0.0.1:1456/oauth/callback"]
            (root/"browser-query").write_text(json.dumps(query))
            for state, status in [("wrong", 400), (query["state"][0], 200)]:
                target = "/oauth/callback?" + urlencode({"state": state, "code": "code-fixture"})
                with socket.create_connection(("127.0.0.1", 1456), timeout=3) as client:
                    client.sendall(f"GET {target} HTTP/1.1\r\n".encode())
                    assert not select.select([client], [], [], 0.15)[0], "Radius answered an incomplete request"
                    client.sendall(b"Host: 127.0.0.1\r\nConnection: close\r\n\r\n")
                    with http.client.HTTPResponse(client) as response:
                        response.begin()
                        assert response.status == status, response.status
                        assert response.read(), "Missing browser callback response body"
            expect(b"Signed in to Radius")
        else:
            expect(b"Operation not permitted")
        expect(b"\x1b[7m \x1b[0m")
        assert (root / "discovery").exists()
        auth = root / "auth.json"
        before = auth.read_bytes() if auth.exists() else None
        login("device")
        expect(b"TRY-123")
        os.write(master, b"\x1b")
        expect(b"Use an API key")  # Esc goes back one screen
        os.write(master, b"\x1b")
        expect(b"\x1b[7m \x1b[0m")
        assert (auth.read_bytes() if auth.exists() else None) == before
        (root/"deny").touch()
        login("device")
        expect(b"Device authorization was denied.")
        expect(b"\x1b[7m \x1b[0m")
        (root/"deny").unlink()
        (root/"pending").unlink(missing_ok=True)
        login("device")
        expect(b"Signed in to Radius")
        expect(b"\x1b[7m \x1b[0m")
        doc = json.loads(auth.read_text())
        record = doc["radius"]
        assert record["access"] == "access-fixture-device" and record["type"] == "oauth"
        assert record["scope"] == "gateway offline_access" and (root/"pending").exists()
        assert 3400 < record["expires"]/1000-time.time() < 3541
        record["expires"] = 0
        auth.write_text(json.dumps(doc))
        send("/share")
        expect(b"Share URL: https://example.invalid/share")
        assert json.loads(auth.read_text())["radius"]["refresh"] == "refresh-fixture-rotated"
        expect(b"\x1b[7m \x1b[0m")
        (root/"models.json").write_text(json.dumps({"providers": {"local-radius": {
            "name": "Local Radius", "oauth": "radius", "baseUrl": "alias.example.invalid/v1/",
            "api": "pi-messages", "models": []}}}))
        (root/"alias").touch()
        login("device", "local-radius", "Local Radius")
        expect(b"Signed in to Local Radius")
        expect(b"\x1b[7m \x1b[0m")
        doc = json.loads(auth.read_text())
        assert doc["local-radius"]["access"] == "access-fixture-device"
        doc["local-radius"]["expires"] = 0
        auth.write_text(json.dumps(doc))
        printed = subprocess.run([sys.argv[1], "auth", "print-bearer-token", "--provider", "local-radius",
                                  "--min-expiry", "5m"], cwd=root, env=env, capture_output=True, timeout=15)
        assert printed.returncode == 0 and printed.stdout.strip() == b"access-fixture-rotated", printed.stderr
        send("/quit")
        assert drain_wait(proc, 10, master) == 0
    finally:
        proc.kill()
        proc.wait()
        os.close(master)
