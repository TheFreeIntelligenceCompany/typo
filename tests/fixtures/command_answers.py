"""What slash commands and `-p` answer, in full screen, where printed text is painted over."""
from pty_helpers import drain_wait

import fcntl
import json
import os
from pathlib import Path
import pty
import re
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time

def _inherited():
    """The developer's own credentials and settings must not reach this fixture.
    `TYPO_AGENT_DIR` outranks the `PI_CODING_AGENT_DIR` these fixtures set
    (`resources::agent_dir`) and `TYPO_OFFLINE` is honoured beside `PI_OFFLINE`
    (`resources::offline`), so both are dropped rather than pinned. Names are matched by
    shape, not listed: thirty key-shaped variables exist today. Tracked in #140."""
    import os as _os
    return {k: v for k, v in _os.environ.items()
            if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                "_CREDENTIALS", "_BASE_URL"))
                    or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                     "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                    or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))}



with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    (root / "settings.json").write_text(json.dumps({"defaultProvider": "fixture", "defaultModel": "a"}))
    # Nothing listens on port 9, so the request fails as a lost connection does.
    (root / "models.json").write_text(json.dumps({"providers": {"fixture": {"apiKey": "test",
        "baseUrl": "http://127.0.0.1:9", "models": [{"id": "a"}]}}}))
    (root / "notes.txt").write_text("not a session\n")
    modes = root / "agents"
    modes.mkdir()
    (modes / "wordy.md").write_text("---\nname: wordy\ndescription: " + "goes on and on " * 8 +
                                    "until the very last-word\n---\nBe brief.\n")
    environment = dict(_inherited(), HOME=folder, PI_CODING_AGENT_DIR=folder, PI_OFFLINE="1", NO_PROXY="127.0.0.1")

    printed = subprocess.run([sys.argv[1], "--no-session", "--no-extensions", "-p", "say hi"], cwd=root,
                             env=environment, stdin=subprocess.DEVNULL, capture_output=True, timeout=120)
    assert printed.returncode == 1, printed
    assert b"Could not reach" in printed.stderr and b"curl" not in printed.stderr, printed.stderr

    master, slave = pty.openpty()

    def size(rows):
        fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", rows, 100, 0, 0))

    size(40)
    proc = subprocess.Popen([sys.argv[1], "--tui-mode", "fullscreen"], cwd=root,
                            env=environment, stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)
    pending = bytearray()

    def pump(until):
        if select.select([master], [], [], max(0, min(0.05, until - time.monotonic())))[0]:
            pending.extend(os.read(master, 32768))

    def settle(seconds=0.5):
        limit = time.monotonic() + seconds
        while time.monotonic() < limit:
            pump(limit)

    def plain():
        return re.sub(rb"\x1b\[[0-9;?]*[a-zA-Z]", b"", bytes(pending))

    def expect(marker, timeout=30):
        limit = time.monotonic() + timeout
        while marker.encode() not in plain():
            assert time.monotonic() < limit, (marker, re.sub("─+", "-", plain().decode(errors="replace"))[-900:])
            pump(limit)

    def type_line(line):
        settle()
        pending.clear()
        os.write(master, line.encode() + b"\r")

    def kept(marker, rows):
        """Still there after the whole screen is painted again."""
        settle()
        pending.clear()
        size(rows)
        proc.send_signal(28)  # SIGWINCH
        expect(marker)

    try:
        expect("run freely")
        type_line("/llama")
        expect("Configure llama.cpp with /login llama.cpp")
        kept("Configure llama.cpp with /login llama.cpp", 41)
        type_line("/changelog")
        expect("What's New")
        kept("What's New", 42)
        type_line("/tools hidden")
        expect("This needs FreePi. Run /free on.")
        type_line("/import notes.txt")
        expect("Cannot import notes.txt: not a session file.")
        type_line("say hi")  # there is nothing to export before a message
        expect("to send your message again")  # not while it still tries again: that would hold the next line
        type_line("/export /nonexistent_zz/a.html")
        expect("Could not save /nonexistent_zz/a.html.")
        assert b"os error" not in plain() and b"Could not export to" not in plain(), plain()
        type_line("/loop 5m water the plants")
        expect("Stop it in /panel")
        job = re.search(rb"Loop (\S+) scheduled", plain()).group(1).decode() if re.search(rb"Loop (\S+) scheduled", plain()) else sys.exit(repr(plain()[-1500:]))
        type_line(f"/loop pause {job}")
        expect("Paused water the plants.")
        type_line(f"/loop resume {job}")
        expect("Resumed water the plants.")
        type_line("/mode")
        expect("Agent mode")
        expect("last-word")
        os.write(master, b"\x1b")
        type_line("/quit")
        assert drain_wait(proc, 10, master) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
