"""Exercise the native completion provider without an extension host."""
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

for mode in ("regular","fullscreen"):
    with tempfile.TemporaryDirectory() as folder:
        home=Path(folder)
        root=home/"project"
        folder_with_spaces=root/"notes and drafts"
        folder_with_spaces.mkdir(parents=True)
        (folder_with_spaces/"world.md").write_text("hello")
        (root/"deep").mkdir()
        (root/"deep"/"visible-report.md").write_text("")
        (root/"ignored").mkdir()
        (root/"ignored"/"secret-report.md").write_text("")
        (root/"deep"/"loop").symlink_to(root,target_is_directory=True)
        (root/".gitignore").write_text("ignored/\n")
        (home/"models.json").write_text(json.dumps({"providers":{"fixture":{"api":"openai-completions","apiKey":"fixture","baseUrl":"https://example.invalid","models":[{"id":"alpha","reasoning":True},{"id":"beta"}]}}}))
        (home/"settings.json").write_text(json.dumps({"defaultProvider":"fixture","defaultModel":"alpha","enabledModels":["fixture/alpha"]}))
        master,slave=pty.openpty()
        child=subprocess.Popen([sys.argv[1],"--no-session","--no-extensions","--tui-mode",mode],cwd=root,stdin=slave,stdout=slave,stderr=slave,env={"PATH":os.environ["PATH"],"HOME":folder,"PI_CODING_AGENT_DIR":folder,"NO_COLOR":"1"})
        os.close(slave)
        buf=bytearray()
        def expect(text,timeout=30):
            marker=text.encode()
            deadline=time.monotonic()+timeout
            while marker not in buf:
                remaining=deadline-time.monotonic()
                assert remaining>0 and select.select([master],[],[],remaining)[0],(mode,text,buf[-1200:])
                buf.extend(os.read(master,32768))
            cut=buf.index(marker)+len(marker)
            seen=bytes(buf[:cut])
            del buf[:cut]
            return seen
        def send(keys):
            os.write(master,keys)
        clear=b"\x01\x0b"
        try:
            expect("\x1b[7m \x1b[0m",90)
            send(b"notes\t")
            expect('"notes and drafts/\x1b[7m"')
            send(b"wo\t")
            expect('"notes and drafts/world.md')
            send(clear+b"see @report")
            expect("→ visible-report.md")
            expect("deep/visible-report.md")
            send(b"\t")
            expect("see @deep/visible-report.md ")
            send(clear+b"/model al")
            expect("→ alpha")
            send(b"\t")
            expect("/model fixture/alpha")
            send(clear+b"/thinking hi")
            expect("→ high")
            send(b"\r")
            expect("/thinking high")
            send(clear+b"/login openro")
            expect("→ openrouter")
            expect("OpenRouter")
            send(b"\t")
            expect("/login openrouter")
            send(clear+b"/quit \r")
            assert drain_wait(child, 10, master) == 0
        finally:
            child.kill();child.wait();os.close(master)
