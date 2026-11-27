"""Exercise fullscreen transcript scroll keys with a real screen size and a live draft."""
import fcntl
import json
import os
from pathlib import Path
import pty
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    (root / "settings.json").write_text(json.dumps({"quietStartup": "header"}))
    path = root / "transcripts/history.jsonl"
    path.parent.mkdir()
    entries = [dict(type="session", version=3, id="viewport", cwd=tmp)]
    for i in range(18):
        entries.append(dict(type="message", id=str(i), parentId=str(i-1) if i else None,
                            message=dict(role="assistant" if i % 2 else "user", content=f"row-{i:02}")))
    path.write_text("".join(json.dumps(e) + "\n" for e in entries))
    (root / "keybindings.json").write_text(json.dumps({"tui.altScreen.halfPageDown":"f6",
        "tui.altScreen.lineDown":["f7", "ctrl+pageDown", "ctrl+right", "ctrl+backspace"],
        "tui.altScreen.lineUp":["f8", "ctrl+pageUp", "ctrl+left", "shift+x", "alt+backspace"]}))
    master, slave = pty.openpty()
    def resize(height,width):
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", height,width,0,0))
    resize(9,40)
    proc = subprocess.Popen([sys.argv[1], "--session",str(path),"--tui-mode","fullscreen"],
        stdin=slave,stdout=slave,stderr=slave,cwd=root,env=dict(os.environ,HOME=tmp,PI_OFFLINE="1",
        PI_CODING_AGENT_DIR=tmp,WT_SESSION="fixture",SSH_CONNECTION="",SSH_CLIENT="",SSH_TTY=""))
    def until(marker):
        result=bytearray()
        deadline=time.monotonic()+30
        while marker not in result:
            assert select.select([master],[],[],max(0,deadline-time.monotonic()))[0],(marker,result)
            result.extend(os.read(master,32768))
        return bytes(result)
    def frame(keys, first, last, height=9):
        if keys:
            os.write(master,keys)
        screen=until(b"\r\x1b[4C")
        assert b"\x1b[H\x1b[2J" in screen and f"\x1b[{height};1H".encode() in screen,screen
        rows=screen.split(b"\x1b[H\x1b[2J")[-1]
        assert f"row-{first:02}".encode() in rows and f"row-{last:02}".encode() in rows,rows
        if first: assert f"row-{first-1:02}".encode() not in rows,rows
        if last<17: assert f"row-{last+1:02}".encode() not in rows,rows
        assert b"> abc" in rows
    try:
        opening=until(b"row-17")
        assert b"row-00" not in opening and b"row-10" in opening,opening
        os.write(master,b"abc\x02")
        until(b"> abc\r\x1b[4C")
        frame(b"\x1b[5~",6,13)
        frame(b"\x1b[H",0,7)
        frame(b"\x1b[17~",4,11)
        frame(b"\x1b[18~",5,12)
        frame(b"\x1b[19~",4,11)
        frame(b"\x1b[6^",5,12)
        frame(b"\x1b[5^",4,11)
        frame(b"\x1b[57418;5u",5,12)
        frame(b"\x1b[27;2;88~",4,11)
        frame(b"\x1b[57418;5u",5,12)
        frame(b"\x1b[57417;5u",4,11)
        frame(b"\x08",5,12)
        frame(b"\x1b\x08",4,11)
        frame(b"\x1b[1;5A",2,9)
        frame(b"\x1bOb",4,11)
        frame(b"\x1bOa",2,9)
        frame(b"\x1b[1;6B",4,11)
        frame(b"\x1b[6~",8,15)
        frame(b"\x1b[F",10,17)
        resize(7,32)
        frame(b"",12,17,height=7)
        os.write(master,b"!")
        until(b"> ab!c\r\x1b[5C")
        os.write(master,b"\x03/quit\r")
        assert proc.wait(timeout=10)==0
    finally:
        proc.kill()
        proc.wait()
        os.close(master)
        os.close(slave)
