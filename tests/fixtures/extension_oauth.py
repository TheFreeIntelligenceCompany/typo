"""Drive the extension OAuth flow through a terminal, then two independent CLI sessions."""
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

binary, plugin = sys.argv[1:]
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    agent = root / "agent"
    agent.mkdir()
    env = {"SSH_CONNECTION": "test", "PI_OFFLINE":"1","HOME":tmp,"PI_CODING_AGENT_DIR":str(agent),"TERM":"xterm","PATH":tmp+os.pathsep+os.environ["PATH"],"PYTHONDONTWRITEBYTECODE":"1"}
    curl = root / "curl"
    curl.write_text("""#!/bin/sh
cat > "request-$$"
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"fixture reply"},"finish_reason":"stop"}]}'
""")
    curl.chmod(0o700)
    flags = [binary,"--no-session","-e",plugin]
    master,slave=pty.openpty()
    proc=subprocess.Popen([*flags,"--tui-mode","regular"],cwd=root,env=env,stdin=slave,stdout=slave,stderr=slave)
    os.close(slave)
    pending=bytearray()
    def expect(text):
        marker=text.encode()
        deadline=time.monotonic()+30
        while marker not in pending:
            assert select.select([master], [], [],max(0,deadline-time.monotonic()))[0],(text,pending[-650:])
            pending.extend(os.read(master,65536))
        del pending[:pending.index(marker)+len(marker)]
    def send(text):
        os.write(master,text.encode()+b"\r")
    try:
        expect("\x1b[7m \x1b[0m")
        for cancel in [True,False]:
            send("/login oauth-fixture\t")
            expect("Starting fixture sign-in")
            expect("https://offline.invalid/authorize")
            expect("LOCAL-123")
            expect("Choose a tenant")
            send("Development")
            expect("Enter fixture code")
            send("cancel" if cancel else "enter-code")
            if cancel:
                expect("Waiting for cancellation")
                os.write(master,b"\x1b")
                expect("\x1b[7m \x1b[0m")
                assert (agent/"auth.json").read_bytes() == b"{}"
                assert (root/"cancelled").read_text()=="yes"
            else:
                expect("Paste the authorization code")
                send("manual-code")
                expect("Signed in to Fixture Account")
                expect("\x1b[7m \x1b[0m")
        send("/quit")
        assert drain_wait(proc, 10, master) == 0
    finally:
        if proc.poll() is None: proc.kill(); proc.wait()
        os.close(master)
    auth=agent/"auth.json"
    saved=json.loads(auth.read_text())["oauth-fixture"]
    assert saved["type"]=="oauth" and saved["refresh"]=="refresh-secret" and saved["tenant"]=="tenant-id"
    listing=subprocess.run([*flags,"--list-models","oauth-fixture"],cwd=root,env=env,stdin=subprocess.DEVNULL,capture_output=True,text=True,timeout=30,check=True)
    assert "private-small" in listing.stdout
    command=[*flags,"-p","--provider","oauth-fixture","--model","private-small","hello"]
    failed=subprocess.run(command,cwd=root,env={**env,"FAIL_OAUTH_REFRESH":"1"},stdin=subprocess.DEVNULL,capture_output=True,text=True,timeout=30)
    assert "fixture refresh failure" in failed.stderr+failed.stdout
    assert json.loads(auth.read_text())["oauth-fixture"]==saved
    clients=[subprocess.Popen(command,cwd=root,env=env,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True) for _ in range(2)]
    for client in clients:
        stdout,stderr=client.communicate(timeout=30)
        assert client.returncode==0 and stdout.strip()=="fixture reply",(stdout,stderr)
    assert (root/"refreshes").read_text()=="refreshed\n"
    records=list(root.glob("request-*"))
    assert len(records)==2 and all("Bearer tenant-id-new-access" in r.read_text() for r in records)
    assert json.loads(auth.read_text())["oauth-fixture"]["refresh"]=="rotated-secret"
    assert auth.stat().st_mode & 0o077==0
