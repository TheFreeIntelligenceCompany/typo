"""Exercise fullscreen transcript scroll keys with a real screen size and a live draft."""
from pty_helpers import drain_wait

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

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    (root / "settings.json").write_text(json.dumps({"quietStartup": "header", "fullscreenBottomMargin": 0}))
    # Keep the saved model available so the transcript starts below the header.
    (root / "models.json").write_text(json.dumps({"providers": {"fake": {
        "api": "openai-completions", "baseUrl": "http://127.0.0.1:1/v1",
        "apiKey": "fixture", "models": [{"id": "a"}],
    }}}))
    path = root / "transcripts/history.jsonl"
    path.parent.mkdir()
    stamp = "2026-01-01T00:00:00.000Z"
    entries = [dict(type="session", version=3, id="viewport", cwd=str(root), timestamp=stamp)]
    for i in range(18):
        role = "assistant" if i % 2 else "user"
        message = dict(role=role, content=[dict(type="text", text=f"row-{i:02}")],
                       timestamp=i + 1)
        if role == "assistant":
            message.update(dict(api="openai-completions", provider="fake", model="a",
                usage=dict(input=1, output=1, cacheRead=0, cacheWrite=0,
                           totalTokens=2, cost=dict(input=0, output=0, cacheRead=0,
                                                     cacheWrite=0, total=0)),
                stopReason="stop"))
        entries.append(dict(type="message", id=str(i), parentId=str(i-1) if i else None,
                            timestamp=stamp, message=message))
    path.write_text("".join(json.dumps(e) + "\n" for e in entries))
    (root / "keybindings.json").write_text(json.dumps({"tui.altScreen.halfPageDown":"f6",
        "tui.altScreen.lineDown":["f7", "ctrl+pageDown", "ctrl+right", "ctrl+backspace"],
        "tui.altScreen.lineUp":["f8", "ctrl+pageUp", "ctrl+left", "shift+x", "alt+backspace"]}))
    master, slave = pty.openpty()
    def resize(height,width):
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", height,width,0,0))
    # Three editor rows and two footer rows leave eight rows for the transcript.
    resize(13,40)
    proc = subprocess.Popen([sys.argv[1], "--session",str(path),"--tui-mode","fullscreen"],
        stdin=slave,stdout=slave,stderr=slave,cwd=root,env=dict(_inherited(),HOME=tmp,PI_OFFLINE="1",
        PI_CODING_AGENT_DIR=tmp,WT_SESSION="fixture",SSH_CONNECTION="",SSH_CLIENT="",SSH_TTY=""))
    def until(marker):
        result=bytearray()
        deadline=time.monotonic()+30
        while marker not in result:
            assert select.select([master],[],[],max(0,deadline-time.monotonic()))[0],(marker,result)
            result.extend(os.read(master,32768))
        return bytes(result)
    def collect_redraw():
        screen=bytearray()
        deadline=time.monotonic()+30
        while b"\x1b[1;1H" not in screen or b"ab\x1b[7mc\x1b[0m" not in screen:
            assert select.select([master],[],[],max(0,deadline-time.monotonic()))[0],(screen,proc.poll())
            screen.extend(os.read(master,32768))
        return bytes(screen)
    def frame(keys, first, last, header=False):
        if keys:
            while select.select([master],[],[],0)[0]:
                os.read(master,32768)
            os.write(master,keys)
        screen=collect_redraw()
        rows=screen.split(b"\x1b[1;1H")[-1]
        assert (b"typo 0." in rows) == header, rows
        assert f"row-{first:02}".encode() in rows and f"row-{last:02}".encode() in rows,rows
        if first: assert f"row-{first-1:02}".encode() not in rows,rows
        if last<17: assert f"row-{last+1:02}".encode() not in rows,rows
        assert b"ab\x1b[7mc\x1b[0m" in rows
        assert "│".encode() in rows and "┃".encode() in rows,rows
        if last < 17:
            assert b"Jump to latest message" in rows,rows
        else:
            assert b"Jump to latest message" not in rows,rows
    try:
        opening=until(b"row-17")
        assert b"row-00" not in opening and b"row-13" in opening,opening
        os.write(master,b"abc\x02")
        until(b"ab\x1b[7mc\x1b[0m")
        frame(b"\x1b[5~",12,15)
        # The auto scrollbar is transient: it disappears after one second while
        # the jump indicator and the scrolled transcript remain.
        time.sleep(1.15)
        hidden=collect_redraw()
        hidden_rows=hidden.split(b"\x1b[1;1H")[-1]
        assert "│".encode() not in hidden_rows and "┃".encode() not in hidden_rows,hidden_rows
        assert b"Jump to latest message" in hidden_rows,hidden_rows
        assert b"row-12" in hidden_rows and b"row-15" in hidden_rows,hidden_rows
        frame(b"\x1b[H",0,2,header=True)
        frame(b"\x1b[17~",1,4)
        frame(b"\x1b[18~",2,5)
        frame(b"\x1b[19~",1,4)
        frame(b"\x1b[6^",2,5)
        frame(b"\x1b[5^",1,4)
        frame(b"\x1b[57418;5u",2,5)
        frame(b"\x1b[27;2;88~",1,4)
        frame(b"\x1b[57418;5u",2,5)
        frame(b"\x1b[57417;5u",1,4)
        frame(b"\x08",2,5)
        frame(b"\x1b\x08",1,4)
        frame(b"\x1b[1;5A",0,3)
        frame(b"\x1bOb",2,5)
        frame(b"\x1bOa",0,3)
        frame(b"\x1b[1;6B",2,5)
        frame(b"\x1b[6~",4,7)
        frame(b"\x1b[F",14,17)
        resize(11,32)
        frame(b"",15,17)
        os.write(master,b"!")
        until(b"ab!\x1b[7mc\x1b[0m")
        os.write(master,b"\x03/quit\r")
        assert drain_wait(proc, 10, master) == 0
    finally:
        proc.kill()
        proc.wait()
        os.close(master)
        os.close(slave)
