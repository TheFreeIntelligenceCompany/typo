"""Exercise /share against local stand-ins for both upload transports."""
from pty_helpers import drain_wait

import fcntl
import json
import os
import pathlib
import pty
import select
import struct
import signal
import subprocess
import sys
import tempfile
import termios
import time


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
    env = dict(_inherited(), HOME=name, PI_CODING_AGENT_DIR=name, OPENROUTER_API_KEY="fixture",
               PI_SHARE_VIEWER_URL="https://viewer.invalid/", PATH=name + os.pathsep + os.environ["PATH"])
    env.pop("RADIUS_API_KEY", None)
    gh = root / "gh"
    gh.write_text("""#!/usr/bin/env python3
import os,sys,time,pathlib
p=pathlib.Path(os.environ["HOME"])
if sys.argv[1:]==["auth","status"]: sys.exit(0)
assert sys.argv[1:4]==["gist","create","--public=false"]
file=pathlib.Path(sys.argv[4])
assert file.name=="session.html" and "typo by dennisonbertram" in file.read_text()
(p/"gist-path").write_text(str(file.parent))
if (p/"cancel").exists(): time.sleep(30)
print("https://gist.github.com/fixture/id123")
""")
    curl = root / "curl"
    curl.write_text("""#!/usr/bin/env python3
import os,sys,json,pathlib
root=pathlib.Path(os.environ["HOME"])
assert sys.argv[-1]=="https://radius.pi.dev/v1/artifacts?visibility=organization&title=Pi+session"
assert "Authorization: Bearer fixture-radius" in sys.stdin.read()
assert all("fixture-radius" not in arg for arg in sys.argv)
assert "@session.jsonl" in sys.argv
rows=[json.loads(line) for line in pathlib.Path("session.jsonl").read_text().splitlines()]
end=rows[-1]
assert end["customType"]=="pi.share" and end["timestamp"]==rows[0]["timestamp"]
assert end["parentId"]==(rows[-2].get("id") if len(rows)>2 else None)
assert end["data"]["systemPrompt"] and any(t["name"]=="read" for t in end["data"]["tools"])
assert all(set(tool)=={"name","parameters","description"} for tool in end["data"]["tools"])
(root/"radius-path").write_text(os.getcwd())
if (root/"fail").exists(): print('{"error":"denied"}\\n403')
else: print('{"artifact":{"canonical_url":"https://radius.invalid/s"}}\\n201')
""")
    for script in [gh, curl]: script.chmod(0o700)
    session=root/"transcripts/test.jsonl"
    session.parent.mkdir()
    session.write_text("\n".join(json.dumps(row) for row in [
        {"type":"session","version":3,"id":"sharing-test","timestamp":"2025-01-01T00:00:00.000Z","cwd":name},
        {"type":"message","id":"a","parentId":None,"timestamp":"2025-01-01T00:00:00.000Z",
         "message":{"role":"user","content":[{"type":"text","text":"shared branch"}],"timestamp":1}}
    ])+"\n")
    for mode in ("regular", "fullscreen"):
        (root/"cancel").unlink(missing_ok=True)
        (root/"fail").unlink(missing_ok=True)
        (root/"auth.json").unlink(missing_ok=True)
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 80, 0, 0))
        proc = subprocess.Popen([sys.argv[1],"--session",str(session),"--model","openrouter/openai/gpt-4o-mini"],env=env,cwd=root,
                                stdin=slave,stdout=slave,stderr=slave)
        os.close(slave)
        def read_until(needle):
            data = bytearray()
            deadline = time.monotonic() + 30
            while needle not in data:
                assert time.monotonic()<deadline,(needle,data[-2000:])
                assert select.select([master],[],[],max(0,deadline-time.monotonic()))[0],(needle,data[-2000:])
                chunk = os.read(master,16384)
                assert chunk,(needle,data[-2000:])
                data.extend(chunk)
            return data
        def submit(text):
            os.write(master,text.encode()+b"\r")
        rows = 30
        def result(needle):
            """The result of /share; fullscreen must still show it after a repaint."""
            global rows
            read_until(needle)
            if mode == "fullscreen":
                while select.select([master],[],[],1)[0]:
                    os.read(master,16384)
                rows = 61 - rows  # 30 <-> 31
                fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", rows, 80, 0, 0))
                proc.send_signal(signal.SIGWINCH)
                read_until(needle)
        try:
            read_until(b"\x1b[7m \x1b[0m")
            submit("/share")
            result(b"Gist: https://gist.github.com/fixture/id123")
            assert not pathlib.Path((root/"gist-path").read_text()).exists()
            (root/"cancel").touch()
            submit("/share")
            read_until(b"Creating gist...")
            os.write(master,b"\x1b")
            result(b"Share cancelled")
            (root/"auth.json").write_text(json.dumps({"radius":{"type":"api_key","key":"fixture-radius"}}))
            submit("/share")
            result(b"Share URL: https://radius.invalid/s")
            (root/"fail").touch()
            submit("/share")
            read_until(b"Failed to upload Radius artifact: denied")
            assert not pathlib.Path((root/"radius-path").read_text()).exists()
            submit("/quit")
            assert drain_wait(proc, 10, master) == 0
        finally:
            proc.kill()
            proc.wait()
            os.close(master)
