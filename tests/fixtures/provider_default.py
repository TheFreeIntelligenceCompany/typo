"""Connecting a second provider keeps the default; leaving and removing answer as asked."""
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

with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    env = {"HOME": folder, "PI_CODING_AGENT_DIR": folder, "PATH": "/usr/bin:/bin", "TERM": "xterm"}
    default = {"defaultProvider": "openai", "defaultModel": "gpt-5.5"}
    (root / "settings.json").write_text(json.dumps(default))
    (root / "auth.json").write_text(json.dumps({"openai": {"type": "api_key", "key": "sk-made-up"}}))
    master, slave = pty.openpty()
    proc = subprocess.Popen([sys.argv[1], "--no-session", "--offline", "--tui-mode", "regular"], cwd=root, env=env, stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)
    pending, output = bytearray(), bytearray()

    def expect(marker):
        limit = time.monotonic() + 30
        while marker not in pending:
            assert select.select([master], [], [], max(0, limit - time.monotonic()))[0], (marker, bytes(pending[-900:]))
            chunk = os.read(master, 16384)
            pending.extend(chunk)
            output.extend(chunk)
        del pending[:pending.index(marker) + len(marker)]

    def send(text):
        os.write(master, text.encode())

    def chosen():
        settings = json.loads((root / "settings.json").read_text())
        return {key: settings.get(key) for key in default}

    try:
        expect(b"\x1b[7m \x1b[0m")
        # The first key for another provider leaves the default and the model in use alone.
        send("/login\r")
        expect(b"Connect a provider")
        send("groq\r")
        expect(b"API key")
        send("gsk_made_up_key\r")
        expect(b"You are still on gpt-5.5")
        assert chosen() == default, chosen()
        assert "groq" in json.loads((root / "auth.json").read_text())
        expect(b"\x1b[7m \x1b[0m")

        # A second provider whose model is used now does not become the default.
        send("/provider add http://127.0.0.1:9/v1\r")
        expect(b"You are offline")
        time.sleep(0.3)
        send("\r")
        expect(b"Model ID")
        send('"made-up-model"\r')
        expect(b"Selected made-up-model. Next start")
        assert chosen() == default, chosen()
        models = json.loads((root / "models.json").read_text())["providers"]["local-9"]["models"]
        assert [model["id"] for model in models] == ["made-up-model"], models
        expect(b"\x1b[7m \x1b[0m")

        # Ctrl+C on "Leave without saving?" leaves; it does not go back to the key.
        send("/provider add https://models.example.invalid/v1\r")
        expect(b"API key")
        send("made-up-key")
        time.sleep(0.3)
        send("\x1b")
        expect(b"Leave without saving")
        time.sleep(0.3)
        pending.clear()
        send("\x03")
        expect(b"\x1b[7m \x1b[0m")
        assert b"Paste your key" not in pending
        assert list(json.loads((root / "models.json").read_text())["providers"]) == ["local-9"]

        # Esc on "Remove Groq?" stays on Groq; removing it is said on the list.
        send("/provider\r")
        expect(b"Your providers")
        send("Groq\r")
        expect(b"Replace the key")
        send("\x1b[F\r")
        expect(b"Remove Groq?")
        time.sleep(0.7)
        pending.clear()
        send("\x1b")
        expect(b"Replace the key")
        send("\x1b[F\r")
        expect(b"Remove Groq?")
        time.sleep(0.7)
        send("\r")
        expect(b"Removed Groq.")
        assert "groq" not in json.loads((root / "auth.json").read_text())
        assert chosen() == default, chosen()
    finally:
        proc.terminate()
        drain_wait(proc, 10, master)
