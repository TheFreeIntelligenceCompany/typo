"""Cycle Pi's transport selector and inspect the next streamSimple call."""
from pty_helpers import drain_wait
import re

import json
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import tempfile
import time

with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    settings = root / "settings.json"
    version = "1.0.0"
    settings.write_text(json.dumps({"lastChangelogVersion":version,"websockets":False,"customSetting":"preserved","images":{"extra":"keep"}}))
    env = {"HOME":folder, "PI_CODING_AGENT_DIR":folder, "PATH":os.environ["PATH"]}
    args = [sys.argv[1],"--no-session","--tui-mode","regular","-e",sys.argv[2],"--model","scripted/demo"]
    for fresh in [False, True]:
        master, slave = pty.openpty()
        if fresh: args[args.index("regular")] = "fullscreen"
        proc = subprocess.Popen(args,env=env,cwd=root,stdin=slave,stdout=slave,stderr=slave)
        os.close(slave)
        pending=bytearray()
        def expect(needle):
            deadline=time.monotonic()+30
            # The settings list pads its value column; a run of spaces matches any run.
            pattern=re.compile(re.sub(rb"(\\ ){2,}", rb" +", re.escape(needle)))
            while not (found:=pattern.search(pending)):
                assert select.select([master],[],[],max(0,deadline-time.monotonic()))[0],(needle,pending[-500:])
                pending.extend(os.read(master,16384))
            end=found.end()
            seen=bytes(pending[:end])
            del pending[:end]
            return seen
        def send(text):
            os.write(master,text.encode()+b"\r")
        try:
            expect(b"\x1b[7m \x1b[0m")
            if not fresh:
                send("which transport")
                expect(b"request transport = sse")
                expect(b"\x1b[7m \x1b[0m")
                send("/settings")
                # Keys typed before the list is open are lost on a slow machine.
                expect(b"Search:")
                os.write(master,b"trans")
                expect(b"Transport    sse")
                os.write(master,b"\r")
                expect(b"Transport    websocket")
                send("")
                expect(b"Transport    websocket-cached")
                send("")
                expect(b"Transport    auto")
                send("")
                expect(b"Transport    sse")
                send("")
                expect(b"Transport    websocket")
                os.write(master,b"\x1b")
                expect(b"\x1b[7m \x1b[0m")
                assert json.loads(settings.read_text()) == {"lastChangelogVersion":version,"transport":"websocket","customSetting":"preserved","images":{"extra":"keep"}}
                for query, before, after in [
                    ("HTTP idle timeout", "5 min", "disabled"),
                    ("Auto-compact", "on", "off"),
                    ("Auto-resize images", "on", "off"),
                    ("Block images", "off", "on"),
                    ("Hide thinking", "off", "on"),
                    ("Steering mode", "one-at-a-time", "all"),
                    ("Follow-up mode", "one-at-a-time", "all"),
                    ("Terminal progress", "off", "on"),
                    ("Editor padding", "1", "2"),
                ]:
                    send("/settings")
                    expect(b"Search:")
                    os.write(master,query.encode())
                    expect(("→ "+query+"    "+before).encode())
                    send("")
                    expect(("→ "+query+"    "+after).encode())
                    os.write(master,b"\x1b")
                    expect(b"\x1b[7m \x1b[0m")
                # From below the border and the two footer lines, return to the padded input cell.
                expect(b"\x1b[3A\r\x1b[2C")
                saved=json.loads(settings.read_text())
                assert saved["editorPaddingX"] == 2
                assert saved["httpIdleTimeoutMs"] == 0
                assert saved["compaction"]["enabled"] is False
                assert saved["images"] == {"extra":"keep","autoResize":False,"blockImages":True}
                assert saved["terminal"]["showTerminalProgress"] is True and saved["hideThinkingBlock"] is True
                assert saved["steeringMode"] == saved["followUpMode"] == "all"
            send("which transport")
            expect(b"\x1b]9;4;3\x07")
            expect(b"request transport = websocket")
            expect(b"\x1b]9;4;0\x07")
            expect(b"\x1b[7m \x1b[0m")
            if fresh:
                send("show reasoning")
                hidden = expect(b"partial")
                assert b"Thinking..." not in hidden and b"fixture reasoning" not in hidden, hidden
                expect(b"\x1b[7m \x1b[0m")
                send("/settings")
                expect(b"Search:")
                os.write(master,b"Hide thinking\r")
                expect("→ Hide thinking    off".encode())
                os.write(master,b"\x1b")
                expect(b"\x1b[7m \x1b[0m")
                send("show reasoning")
                expect(b"fixture reasoning")
                expect(b"partial")
                expect(b"\x1b[7m \x1b[0m")
            send("/quit")
            assert drain_wait(proc, 10, master) == 0
        finally:
            if proc.poll() is None:proc.kill();proc.wait()
            os.close(master)
