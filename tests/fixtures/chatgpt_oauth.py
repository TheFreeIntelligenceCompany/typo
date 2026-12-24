"""Exercise ChatGPT public-client registration, PKCE, refresh, and the direct Responses request."""
from pty_helpers import drain_wait

import base64, hashlib, json, os, pty, re, select, subprocess, sys, tempfile, time
from pathlib import Path
from urllib.parse import parse_qs, urlencode, urlsplit

if sys.argv[1] == "curl":
    args = sys.argv[2:]
    cfg = sys.stdin.read()
    values = dict(line.split(" = ", 1) for line in cfg.splitlines() if " = " in line)
    data = json.loads(values["data-binary"])
    if "url" in values:
        assert json.loads(values["url"]) == "https://auth.openai.com/api/accounts/oauth/token"
        form = parse_qs(data)
        assert form["resource"] == ["https://api.openai.com/v1"] and form["client_id"] == ["issued-test"]
        if form["grant_type"] == ["authorization_code"]:
            assert form["code"] == ["browser-grant"]
            assert form["redirect_uri"] == [Path("redirect-uri").read_text()]
            challenge = base64.urlsafe_b64encode(hashlib.sha256(form["code_verifier"][0].encode()).digest()).decode().rstrip("=")
            assert challenge == Path("challenge").read_text()
            token = "first"
        else:
            assert form["refresh_token"] in (["refresh-first"], ["refresh-second"])
            token = "second"
        scope = "openid" if Path("missing-scope").exists() else "openid chatgpt.tokens.use.direct"
        print(json.dumps(dict(access_token=token, refresh_token="refresh-"+token, expires_in=7200, id_token="unused", scope=scope)),200,sep="\n",end="")
    else:
        assert args[-1] == "https://api.openai.com/v1/responses"
        assert "authorization: bearer second" in cfg.lower()
        payload=json.loads(data)
        assert not ({"max_output_tokens","prompt_cache_retention","prompt_cache_options"} & payload.keys())
        Path("inferred").touch()
        print('data: {"type":"response.completed","response":{"status":"completed","id":"r","usage":{"input_tokens":1,"output_tokens":0}}}\n')
    sys.exit(0)

with tempfile.TemporaryDirectory() as d:
    root=Path(d)
    for name,body in [("curl",f'exec "{sys.executable}" "{Path(__file__).resolve()}" curl "$@"'),("open","exit 0"),("xdg-open","exit 0")]:
        p=root/name
        p.write_text("#!/bin/sh\n"+body+"\n")
        p.chmod(0o700)
    env=dict(HOME=d,PATH=d+":/bin:/usr/bin",PI_CODING_AGENT_DIR=d,TERM="xterm",PI_CACHE_RETENTION="long")
    master,slave=pty.openpty()
    proc=subprocess.Popen([sys.argv[1],"--no-session","--tui-mode","regular"],cwd=d,env=env,stdin=slave,stdout=slave,stderr=slave)
    os.close(slave)
    buf=bytearray()
    def expect(needle):
        end=time.monotonic()+45
        while needle not in buf:
            assert select.select([master],[],[],max(0,end-time.monotonic()))[0],(
                "terminal did not reach the expected sign-in state"
            )
            buf.extend(os.read(master,32768))
        n=buf.index(needle)+len(needle)
        found=bytes(buf[:n]);del buf[:n]
        return found
    def send(line):
        os.write(master,line.encode()+b"\r")
    def settle(done):
        # The prompt stays live while a turn runs, so the cursor cell only says
        # that the editor redrew. Wait for what the turn itself produces.
        end=time.monotonic()+45
        while not done():
            assert time.monotonic()<end,"the authenticated turn did not finish"
            if select.select([master],[],[],0.05)[0]:
                buf.extend(os.read(master,32768))
    def login(expect_ready=True):
        if expect_ready:
            expect(b"\x1b[7m \x1b[0m")
        send("/login openai\t")
        expect(b"Sign in with ChatGPT")
        send("")
        screen=expect(b"Tab copy link")
        uri=re.search(rb"https://auth.openai.com/api/accounts/authorize[^\r\n\x1b]+",screen).group().decode()
        parsed = urlsplit(uri)
        query = parse_qs(parsed.query)
        redirect_uri = query.get("redirect_uri", [""])[0]
        redirect = urlsplit(redirect_uri)
        assert parsed.scheme == "https" and parsed.netloc == "auth.openai.com"
        assert parsed.path == "/api/accounts/authorize"
        assert redirect.scheme == "http" and redirect.hostname == "127.0.0.1"
        assert redirect.port is not None and 1 <= redirect.port <= 65535
        assert redirect.path == "/auth/callback"
        assert redirect.username is None and redirect.password is None
        assert not redirect.query and not redirect.fragment
        (root/"redirect-uri").write_text(redirect_uri)
        return query, redirect

    def callback_url(redirect, code, state):
        return redirect._replace(
            query=urlencode({"code": code, "client_id": "issued-test", "state": state})
        ).geturl()
    try:
        q, redirect = login()
        send(callback_url(redirect, "bad", "wrong"))
        expect(b"Wrong login")
        os.write(master,b"\x1b")
        expect(b"Use an API key")  # Esc goes back one screen
        os.write(master,b"\x1b")
        expect(b"\x1b[7m \x1b[0m")
        assert (root/"auth.json").read_bytes() == b"{}"
        again, redirect = login(False)
        assert q["ext_agent_host_id"] == again["ext_agent_host_id"] == ["urn:uuid:"+json.loads((root/"settings.json").read_text())["deviceId"]]
        assert again["state"]!=q["state"] and again["nonce"]!=again["state"] and again["client_id"]==["dynamic_agent_client"]
        (root/"challenge").write_text(again["code_challenge"][0])
        send(callback_url(redirect, "browser-grant", again["state"][0]))
        expect(b"Signed in to OpenAI")
        expect(b"\x1b[7m \x1b[0m")
        auth=root/"auth.json"
        doc=json.loads(auth.read_text())
        assert doc["openai"]["clientId"]=="issued-test" and "id_token" not in doc["openai"]
        doc["openai"]["expires"]=0
        auth.write_text(json.dumps(doc))
        send("hello")
        expect(b"\x1b[7m \x1b[0m")
        def refreshed():
            return (root/"inferred").exists() and json.loads(auth.read_text())["openai"]["access"]=="second"
        settle(refreshed)
        send("/quit")
        assert drain_wait(proc, 15, master) == 0
        (root/"missing-scope").touch()
        before=auth.read_bytes()
        check=subprocess.run([sys.argv[1],"auth","print-bearer-token","--provider","openai","--min-expiry","3h"],cwd=d,env=env,capture_output=True,timeout=45)
        assert check.returncode==1 and not check.stdout and auth.read_bytes()==before
    finally:
        if proc.poll() is None: proc.kill();proc.wait()
        os.close(master)
