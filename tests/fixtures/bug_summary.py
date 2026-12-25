"""Exercise bug-report consent, offline handling, cancellation and model summaries."""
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
import zipfile

with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    (root/"models.json").write_text(json.dumps({"providers":{"fixture":{"baseUrl":"https://fixture.invalid/v1","api":"openai-completions","apiKey":"fixture","models":[{"id":"demo","name":"Fixture Model"}]}}}))
    session = root/"transcripts/session.jsonl"
    session.parent.mkdir()
    session.write_text("\n".join(map(json.dumps,[
        {"type":"session","version":3,"id":"summary-test","cwd":directory},
        {"type":"message","id":"a","parentId":None,"message":{"role":"user","content":[{"type":"text","text":"Investigate the saved failure"}],"timestamp":5}},
    ]))+"\n")
    curl = root/"curl"
    curl.write_text("""#!/bin/sh
cat > summary-request
if test -f pause; then exec sleep 30; fi
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"# A generated summary"},"finish_reason":"stop"}]}'
""")
    curl.chmod(0o700)
    master, slave = pty.openpty()
    child = subprocess.Popen([sys.argv[1],"--offline","--tui-mode","regular","--session",str(session),"--model","fixture/demo"],
        cwd=root,env={"PATH":directory+os.pathsep+os.environ["PATH"],"HOME":directory,"PI_CODING_AGENT_DIR":directory},
        stdin=slave,stdout=slave,stderr=slave)
    os.close(slave)
    pending = bytearray()
    def expect(text):
        marker=text.encode()
        deadline=time.monotonic()+30
        while marker not in pending:
            assert select.select([master],[],[],max(0,deadline-time.monotonic()))[0],(marker,pending[-800:])
            pending.extend(os.read(master,32768))
        del pending[:pending.index(marker)+len(marker)]
    def send(data):
        os.write(master,data)
    def report():
        send(b"/bug initial hint\r")
        expect("What went wrong?")
        expect("initial hint")
    def summary_delivery():
        report()
        send(b"\r")
        expect("Include the session transcript?")
        send(b"\x1b[B\r")
        expect("Attach a summary written by Fixture Model instead?")
        send(b"\r")
        expect("Summary: written by Fixture Model")
    try:
        expect("\x1b[7m \x1b[0m")
        report()
        send(b"\x1b")
        expect("Bug report cancelled")
        summary_delivery()
        # Offline, only Export and Cancel are offered, and Esc goes back with the text kept.
        expect("You are offline.")
        send(b"\x1b")
        expect("Attach a summary written by Fixture Model instead?")
        send(b"\x1b")
        expect("Include the session transcript?")
        send(b"\x1b")
        expect("What went wrong?")
        expect("initial hint")
        send(b"\x1b")
        expect("Bug report cancelled")
        assert not (root/"summary-request").exists()
        (root/"pause").touch()
        summary_delivery()
        send(b"\r")
        expect("Writing summary with Fixture Model")
        send(b"\x1b")
        expect("Summary: written by Fixture Model")
        assert not list(root.glob("*.zip"))
        (root/"pause").unlink()
        send(b"\r")
        expect("Bug report exported to:")
        archive, = root.glob("*.zip")
        with zipfile.ZipFile(archive) as zipped:
            assert "session.jsonl" not in zipped.namelist()
            assert zipped.read("summary.md").decode()=="# A generated summary\n"
        body=(root/"summary-request").read_text()
        assert "Investigate the saved failure" in body and "initial hint" in body and "Steps to reproduce" in body
        send(b"/quit\r")
        assert drain_wait(child, 10, master) == 0
    finally:
        child.kill()
        child.wait()
        os.close(master)
