"""Paste into the searchable selectors: line breaks must never act as Enter.

Plays the terminal's part faithfully: paste markers are sent only while the
program has bracketed paste switched on, as a real emulator does.
"""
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


class Screen:
    def __init__(self, args, env, cwd):
        self.master, slave = pty.openpty()
        self.proc = subprocess.Popen(args, env=env, cwd=cwd, stdin=slave, stdout=slave, stderr=slave)
        os.close(slave)
        self.output = bytearray()
        self.seen = 0

    def until(self, marker, timeout=30):
        deadline = time.monotonic() + timeout
        while True:
            text = re.sub(rb"\x1b\[[0-9;?]*[A-Za-z]", b"", bytes(self.output[self.seen:]))
            if marker in text:
                self.seen = len(self.output)
                return
            left = deadline - time.monotonic()
            assert left > 0 and select.select([self.master], [], [], left)[0], (marker, self.proc.poll(), text[-3000:])
            self.output.extend(os.read(self.master, 65536))

    def settle(self, quiet=0.3):
        while select.select([self.master], [], [], quiet)[0]:
            self.output.extend(os.read(self.master, 65536))
        self.seen = len(self.output)

    def type(self, data):
        self.settle()
        os.write(self.master, data)

    def paste(self, text):
        self.settle()
        data = text.replace("\n", "\r").encode()
        if self.output.rfind(b"\x1b[?2004h") > self.output.rfind(b"\x1b[?2004l"):
            data = b"\x1b[200~" + data + b"\x1b[201~"
        os.write(self.master, data)


with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp).resolve()
    sessions = root / "sessions"
    sessions.mkdir()
    entries = [
        dict(type="session", version=3, id="Atlas", cwd=str(root), timestamp="2026-01-01T00:00:00Z"),
        dict(type="message", id="a", parentId=None, message=dict(role="user", content="history of Atlas")),
        dict(type="session_info", id="b", parentId="a", name="Atlas"),
    ]
    (sessions / "Atlas.jsonl").write_text("".join(json.dumps(e) + "\n" for e in entries))
    (root / "skills" / "demo").mkdir(parents=True)
    (root / "skills" / "demo" / "SKILL.md").write_text("---\nname: demo\ndescription: demo\n---\n")
    providers = {"fixture": {"baseUrl": "http://localhost.invalid", "apiKey": "unused",
                             "models": [{"id": "test-one"}, {"id": "test-two"}]}}
    (root / "models.json").write_text(json.dumps({"providers": providers}))
    env = dict(_inherited(), HOME=str(root), PI_CODING_AGENT_DIR=str(root),
               PI_CODING_AGENT_SESSION_DIR=str(sessions), PI_OFFLINE="1", TERM="xterm-256color")
    binary = sys.argv[1]

    # /resume: a line break in the paste must not open the highlighted session.
    screen = Screen([binary, "--resume"], env, root)
    try:
        screen.until(b"Resume a session")
        screen.paste("Atl\nas")
        screen.until(b"Search: Atlas")
        screen.type(b"\r")
        screen.until(b"history of Atlas")

        screen.type(b"/settings\r")
        screen.until(b"Settings")
        screen.paste("compact\nsecond line\n")
        screen.until(b"Search: compactsecond line")
        screen.type(b"\x1b")

        screen.type(b"/tree\r")
        screen.until(b"Session tree")
        screen.paste("hist\nory\n")
        screen.until(b"Search: history")
        screen.type(b"\x1b")
        screen.type(b"\x1b")

        screen.type(b"/scoped-models\r")
        screen.until(b"Enter toggle")
        screen.paste("test\n-two")
        screen.until(b"Search: test-two")
        screen.type(b"\x1b")

        screen.type(b"/login\r")
        screen.until(b"type a name or paste an address")
        screen.paste("open\nrouter\n")
        screen.until(b"Search: openrouter")
        screen.type(b"\x1b")
    finally:
        screen.proc.kill()
        screen.proc.wait()

    screen = Screen([binary, "config"], env, root)
    try:
        screen.until(b"demo")
        screen.paste("de\nmo")
        screen.until(b"Search: demo")
        screen.type(b"\x1b")
        assert drain_wait(screen.proc, 10, screen.master) == 0
    finally:
        screen.proc.kill()
        screen.proc.wait()
    settings = root / "settings.json"
    assert not settings.exists() or "compaction" not in settings.read_text(), settings.read_text()
