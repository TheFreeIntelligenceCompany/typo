"""Fork an off-branch message in a real terminal and edit it before submission."""
from pty_helpers import drain_wait

import fcntl
import json
import os
import re
from pathlib import Path
import pty
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time


def message(entry, parent, role, text):
    return dict(type="message", id=entry, parentId=parent, message=dict(
        role=role, content=[dict(type="text", text=text)], timestamp=1))


for mode in ("fullscreen", "regular"):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder).resolve()
        source = root / "transcripts/original.jsonl"
        source.parent.mkdir()
        rows = [
            dict(type="session", version=3, id="parent", cwd=str(root)),
            message("u1", None, "user", "first question"),
            dict(type="label", id="oldlabel", parentId="u1", targetId="u1", label="old title", timestamp="t1"),
            message("a1", "oldlabel", "assistant", "shared reply"),
            message("u2", "a1", "user", "sibling question\nsecond line"),
            message("a2", "u2", "assistant", "excluded sibling reply"),
            message("u3", "a1", "user", "active question"),
            dict(type="label", id="newlabel", parentId="u3", targetId="u1", label="shared topic", timestamp="t2"),
        ]
        rows[3]["message"].update(provider="fixture", model="auto", responseModel="actual",
                                  usage=dict(input=1200, cacheRead=6000, cacheWrite=800, output=2000,
                                             cost=dict(total=0.25)))
        rows[5]["message"].update(provider="fixture", model="second", usage=dict(
            input=10000, output=12, cost=dict(input=0.1, total=0.125)))
        if mode == "regular":
            (root / "settings.json").write_text(json.dumps({"cacheWarming": "idle"}))
        else:
            (root / "settings.json").write_text(json.dumps({"doubleEscapeAction": "fork"}))
        original = "".join(json.dumps(row) + "\n" for row in rows)
        source.write_text(original)
        curl = root / "curl"
        curl.write_text("""#!/bin/sh
cat > request
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"fork response"},"finish_reason":"stop"}],"usage":{"prompt_tokens":20,"completion_tokens":34567}}'
""")
        curl.chmod(0o700)
        env = dict(PATH=folder + os.pathsep + os.environ["PATH"], HOME=folder,
                   PI_CODING_AGENT_DIR=folder, OPENROUTER_API_KEY="fixture", PI_OFFLINE="1")
        custom = mode == "regular"
        if custom:
            (root / "keybindings.json").write_text(json.dumps({
                "selectUp": "j", "tui.select.up": "k",
                "app.session.fork": "f3", "selectConfirm": "f6", "tui.select.cancel": ["q", "alt+q"]
            }))
        hint = b"q/alt+q cancel" if custom else b"Esc cancel"
        extension = root / "fork.cjs"
        extension.write_text("""const fs = require("node:fs");
module.exports = pi=>pi.on("session_before_fork",event=>{
    fs.appendFileSync("fork-events", JSON.stringify(event)+"\\n");
    return {cancel:event.entryId==="u3"};
});""")
        master, slave = pty.openpty()
        proc = subprocess.Popen([sys.argv[1], "--session", str(source), "--tui-mode", mode, "-e", str(extension)],
                                cwd=root, env=env, stdin=slave, stdout=slave, stderr=slave)

        def until(marker, timeout=5):
            buf = bytearray()
            deadline = time.monotonic() + timeout
            while marker not in buf:
                assert select.select([master], [], [], max(0, deadline-time.monotonic()))[0], buf
                buf.extend(os.read(master, 16384))
            return buf

        try:
            until(b"active question", timeout=30)
            os.write(master, b"\x1b[A")
            until(b"\x1b[7ma\x1b[0mctive question")
            os.write(master, b"\x1b[A")
            until(b"\x1b[7mf\x1b[0mirst question")
            os.write(master, b"\x03")
            until(b"\x1b[7m \x1b[0m")
            # The report is taller than 24 rows; give the viewport room for every line.
            fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", 60, 200, 0, 0))
            until(b"\x1b[7m \x1b[0m")
            os.write(master, b"/session\r")
            # Compare text rows: fullscreen positions rows with escapes, and command output has a margin.
            stats = b"\n".join(row.strip() for row in re.sub(rb"\x1b\[[0-9;?]*[A-Za-z]", b"\n", re.sub(rb"\x1b\[[0-9;]*m", b"", until(b"Cache Re-billed:").replace(b"\r", b""))).split(b"\n") if row.strip())
            assert b"Total: 5\nUser: 3\nAssistant: 2\nTools: 0 calls, 0 results" in stats
            assert b"Input: 18,000\nCached: 6,000 (33.3%)\nUncached: 12,000 (800 written to cache)" in stats
            assert b"Output: 2,012\nTotal: 20,012" in stats
            warming = b"idle" if mode == "regular" else b"streaming"
            assert b"Cache Warming\nMode: " + warming + b"\nStatus: Inactive (waiting for first request)" in stats
            assert b"Total: $0.375" in stats and b"fixture/actual: $0.250 (10k tokens)" in stats
            before_fork = source.read_bytes()
            os.write(master, b"draft\x1bOR" if custom else b"\x1b[27u\x1b[27u")
            first = until(hint)
            # The cursor is accent and the selected text bold (Pi's look); compare the text.
            plain_first = re.sub(rb"\x1b\[[0-9;]*m", b"", first)
            assert "› active question".encode() in plain_first and b"Message 3 of 3" in plain_first
            if custom:
                assert b"k/" in first and b"f6 fork" in first
                os.write(master, b"\x03\r")
                assert b"Message 3 of 3" in until(hint)
            os.write(master, b"q" if custom else b"\x1b")
            until(b"draft\x1b[7m \x1b[0m" if custom else b"\x1b[7m \x1b[0m")
            os.write(master, b"\x1bOR" if custom else b"/fork\r")
            until(hint)
            os.write(master, b"\x1b[17~" if custom else b"\r")
            until(b"Fork cancelled")
            assert list(source.parent.glob("*.jsonl")) == [source]
            os.write(master, b"\x1bOR" if custom else b"/fork\r")
            until(hint)
            os.write(master, b"k" if custom else b"\x1b[A")
            assert "› sibling question second line".encode() in re.sub(rb"\x1b\[[0-9;]*m", b"", until(hint))
            os.write(master, b"\x1b[17~" if custom else b"\r")
            until(b"second line")
            assert not (root / "request").exists()
            os.write(master, b" revised\r")
            # Both editors can show the streamed reply. The refreshed footer first
            # includes its 34,567 output tokens when the idle editor takes over.
            completed = until("↓37k".encode(), timeout=30)
            assert b"fork response" in completed, completed
            req = (root / "request").read_text().splitlines()[-1]
            prompt = json.loads(json.loads(req.removeprefix("data-binary = ")))["messages"]
            assert prompt[-1]["content"][0]["text"] == "sibling question\nsecond line revised", prompt
            assert any(m["content"] == "shared reply" for m in prompt)
            assert [m["content"] for m in prompt if m["role"] == "user"] == [
                [{"type": "text", "text": "first question"}],
                [{"type": "text", "text": "sibling question\nsecond line revised"}],
            ]
            assert all(m["content"] != "excluded sibling reply" for m in prompt)
            # The custom selector binds q to cancel, including in the slash menu.
            os.write(master, b"\x04" if custom else b"/quit\r")
            until(b"To resume this session:")
            assert drain_wait(proc, 5, master) == 0
            assert source.read_bytes() == before_fork
            assert [json.loads(line) for line in (root / "fork-events").read_text().splitlines()] == [
                dict(type="session_before_fork", entryId=entry, position="before") for entry in ("u3","u2")
            ]
            fork, = (p for p in source.parent.glob("*.jsonl") if p != source)
            copied = [json.loads(line) for line in fork.read_text().splitlines()]
            assert Path(copied[0]["parentSession"]).resolve() == source
            assert copied[0]["id"] != "parent"
            assert [e["id"] for e in copied[1:3]] == ["u1", "a1"]
            assert copied[2]["parentId"] == "u1"
            label, = (e for e in copied if e["type"] == "label")
            assert label["label"] == "shared topic" and label["timestamp"] == "t2"
            assert label["targetId"] == "u1" and label["parentId"] == "a1"
            assert label["id"] not in ("oldlabel", "newlabel")
            assert not any(e.get("id") in ("u2", "u3", "a2") for e in copied)
        finally:
            proc.kill()
            proc.wait()
            os.close(master)
            os.close(slave)
