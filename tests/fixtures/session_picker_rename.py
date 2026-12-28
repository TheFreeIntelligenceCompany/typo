"""Rename a searched session and keep it selected when the rows reorder."""
import json
import os
import pathlib
import pty
import re
import select
import subprocess
import sys
import tempfile
import time

from pty_helpers import drain_wait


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

with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp).resolve()
    sessions = root / "sessions"
    sessions.mkdir()
    # Newest first, so the two equal matches list "s1" above "s2".
    for name, title, day in (("s1", "Atlas one", 2), ("s2", "Atlas two", 1)):
        entries = [
            dict(type="session", version=3, id=name, cwd=str(root), timestamp=f"2026-01-0{day}T00:00:00Z"),
            dict(type="message", id="a", parentId=None, timestamp=f"2026-01-0{day}T00:00:00Z",
                 message=dict(role="user", content="history of " + name)),
            dict(type="session_info", id="b", parentId="a", name=title),
        ]
        (sessions / (name + ".jsonl")).write_text("".join(json.dumps(e) + "\n" for e in entries))

    providers = {"fixture": {"baseUrl": "http://localhost.invalid", "apiKey": "dummy",
                             "models": [{"id": "test-one"}]}}
    (root / "models.json").write_text(json.dumps({"providers": providers}))
    env = dict(_inherited(), PI_CODING_AGENT_DIR=str(root), PI_CODING_AGENT_SESSION_DIR=str(sessions))
    master, slave = pty.openpty()
    proc = subprocess.Popen([sys.argv[1], "--resume"], env=env, cwd=root,
                            stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)

    def until(marker, timeout=30):
        buf = bytearray()
        deadline = time.monotonic() + timeout
        while marker not in re.sub(rb"\x1b\[[0-9;?]*[a-zA-Z]", b"", bytes(buf)):
            assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], (marker, proc.poll(), buf)
            buf.extend(os.read(master, 32768))
        return re.sub(rb"\x1b\[[0-9;?]*[a-zA-Z]", b"", bytes(buf))

    try:
        # A session is renamed from the list of the chat that has one open.
        until(b"Esc cancel")
        os.write(master, b"\r")
        until(b"history of s1")
        os.write(master, b"/resume\r")
        until(b"Esc cancel")
        os.write(master, b"Atlas")
        until(b"Search: Atlas")
        os.write(master, b"\x12")
        until(b"Enter save")
        os.write(master, b"\x15the project Atlas\r")
        # The later match now ranks second; the selection goes with it, so
        # Enter opens the renamed session and not the one now in its old row.
        until(b"the project Atlas")
        time.sleep(0.5)
        os.write(master, b"\r")
        screen = until(b"Resumed session")
        assert b"history of s1" in screen and b"history of s2" not in screen, screen
        os.write(master, b"/quit\r")
        assert drain_wait(proc, 10, master) == 0
    finally:
        proc.kill()
        proc.wait()
        os.close(master)
