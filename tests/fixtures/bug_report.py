"""Exercise real consent dialogs, then check exported files and mocked multipart delivery."""
from pty_helpers import drain_wait

import json
import os
import pathlib
import pty
import select
import subprocess
import sys
import tempfile
import time
import zipfile


# The developer's own credentials and settings must not reach this fixture.
# `TYPO_AGENT_DIR` outranks the `PI_CODING_AGENT_DIR` set below (`resources::agent_dir`) and
# `TYPO_OFFLINE` is honoured beside `PI_OFFLINE` (`resources::offline`), so both are dropped
# rather than pinned. Names are matched by shape, not listed: thirty key-shaped variables
# exist today. Tracked in #140.
def _inherited():
    return {k: v for k, v in os.environ.items()
            if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                "_CREDENTIALS", "_BASE_URL"))
                    or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                     "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                    or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))}

with tempfile.TemporaryDirectory() as name:
    root = pathlib.Path(name)
    extension = root / "report-extension.mjs"
    extension.write_text('export default pi => pi.on("session_start", () => { throw Error("fixture startup hook failed"); });')
    session = root / "transcripts/conversation.jsonl"
    session.parent.mkdir()
    stamp = "2026-01-01T00:00:00.000Z"
    rows = [
        {"type":"session","id":"report-fixture","timestamp":stamp,"version":3,"cwd":name},
        {"type":"message","id":"user","parentId":None,"timestamp":stamp,"message":{
            "role":"user","content":[{"type":"text","text":"fixture transcript marker"}],"timestamp":1}},
        {"type":"message","id":"assistant","parentId":"user","timestamp":stamp,"message":{
            "role":"assistant","api":"openai-completions","provider":"openrouter","model":"fixture",
            "content":[],"timestamp":2,"stopReason":"error","errorMessage":"fixture provider failure"}}]
    session.write_text("".join(json.dumps(row)+"\n" for row in rows))
    (root/"settings.json").write_text(json.dumps({"trackingId":"private-tracking","custom":{
        "apiKey":"private-key","link":"https://x.invalid/?access_token=private-query"}}))
    (root/"crashes.json").write_text(json.dumps([{"timestamp":stamp,"message":"prior crash","notified":True}]))
    curl = root/"curl"
    curl.write_text("""#!/usr/bin/env python3
import json,sys,pathlib,os
args=sys.argv[1:]
assert args[-1]=="https://bugs.invalid/v1/bug-reports",args
assert sys.stdin.read()==""
forms=[args[i+1] for i,arg in enumerate(args) if arg=="--form"]
assert sorted(x.split("=")[0] for x in forms)==["diagnostics.json","report.json"],forms
meta=json.loads(pathlib.Path("report.json").read_text())
assert meta["hint"]=="upload only" and not meta["session"]["included"] and "cwd" not in meta["session"]
pathlib.Path(os.environ["HOME"],"upload-meta").write_text(meta["id"])
print('{"ok":true,"bug_report":{"id":"server-report-id"}}\\n201')
""")
    curl.chmod(0o700)
    env = dict(_inherited(), HOME=name,PI_CODING_AGENT_DIR=name,OPENROUTER_API_KEY="fixture",
               PI_RADIUS_GATEWAY="bugs.invalid",PATH=name+os.pathsep+os.environ["PATH"],
               # The Python `curl` can outlive typo; Apple's python caches bytecode under HOME,
               # which would race the temporary directory's removal.
               PYTHONDONTWRITEBYTECODE="1")
    env.pop("PI_OFFLINE",None)
    env.pop("RADIUS_API_KEY",None)
    master,slave=pty.openpty()
    proc=subprocess.Popen([sys.argv[1],"-e",str(extension),"--session",str(session),"--model","openrouter/openai/gpt-4o-mini"],
                          stdin=slave,stdout=slave,stderr=slave,cwd=name,env=env)
    os.close(slave)
    def wait(text):
        data=bytearray()
        end=time.monotonic()+30
        while text not in data:
            assert time.monotonic()<end,(text,data[-2000:])
            assert select.select([master],[],[],max(0,end-time.monotonic()))[0],(text,data[-2000:])
            chunk=os.read(master,16384)
            assert chunk,(text,data[-2000:])
            data.extend(chunk)
        return bytes(data)
    def send(data): os.write(master,data)
    try:
        wait(b"\x1b[7m \x1b[0m")
        send(b"/bug zip fixture\r"); wait(b"Report a bug"); send(b"\r")
        wait(b"Include the session transcript?"); send(b"\r")
        wait(b"Export as Zip"); send(b"\x1b[B\r")
        wait(b"Bug report exported to:")
        archive,=root.glob("pi-bug-report-*.zip")
        with zipfile.ZipFile(archive) as z:
            assert z.testzip() is None
            assert set(z.namelist())=={"report.json","session.jsonl","diagnostics.json"}
            blob=z.read("report.json")
            assert not any(s in blob for s in (b"private-key",b"private-query",b"private-tracking"))
            metadata=json.loads(blob)
            registered, = metadata["extensions"]
            assert pathlib.Path(registered["path"]).samefile(extension) and registered["scope"]=="temporary"
            assert registered["source"]=="cli" and registered["origin"]=="top-level" and not registered["hidden"]
            failure, = metadata["extensionErrors"]
            assert pathlib.Path(failure["path"]).samefile(extension) and failure["error"]=="fixture startup hook failed"
            assert metadata["hint"]=="zip fixture" and metadata["session"]["included"] and pathlib.Path(metadata["session"]["cwd"]).samefile(root),(metadata["hint"],metadata["session"])
            assert metadata["session"]["id"]=="report-fixture"
            snapshot=[json.loads(line) for line in z.read("session.jsonl").splitlines()]
            assert snapshot[-1]["customType"]=="pi.share" and b"fixture transcript marker" in z.read("session.jsonl")
            diag=json.loads(z.read("diagnostics.json"))
            assert diag["assistant"][0]["errorMessage"]=="fixture provider failure" and diag["crashes"][0]["message"]=="prior crash"
            assert "notified" not in diag["crashes"][0] and b"fixture transcript marker" not in z.read("diagnostics.json")
        send(b"/bug upload only\r");wait(b"Report a bug");send(b"\r")
        wait(b"Include the session transcript?");send(b"\x1b[B\r")
        wait(b"summary");send(b"\x1b[B\r")
        wait(b"Upload Report");send(b"\r")
        wait(b"server-report-id")
        send(b"/quit\r")
        assert drain_wait(proc, 15, master) == 0
        records=[r["data"] for r in map(json.loads,session.read_text().splitlines()) if r.get("customType")=="pi.bug-report"]
        assert len(records)==2 and records[0]["delivery"]=="zip" and pathlib.Path(records[0]["path"]).samefile(archive)
        assert records[1]["delivery"]=="upload" and records[1]["id"]==(root/"upload-meta").read_text()
    finally:
        proc.kill()
        proc.wait()
        os.close(master)
