"""Add a provider by address on a real PTY: a web page is caught before any key is asked for,
and a saved provider can be renamed without losing its ID, and moved without losing its format."""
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
    web = subprocess.Popen([sys.executable, "-u", "-m", "http.server", "0", "--bind", "127.0.0.1"], cwd=root, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    port = web.stdout.readline().decode().split(" port ")[1].split()[0]
    env = {"HOME": folder, "PI_CODING_AGENT_DIR": folder, "PATH": "/usr/bin:/bin", "TERM": "xterm"}
    models = root / "models.json"
    models.write_text(json.dumps({"providers": {"acme": {"name": "Acme", "baseUrl": f"http://127.0.0.1:{port}/v1", "api": "openai-completions", "models": [{"id": "test"}]}, "relay": {"name": "Relay", "baseUrl": f"http://127.0.0.1:{port}", "api": "anthropic-messages", "apiKey": "local", "models": [{"id": "test"}]}, "vault": {"name": "Vault", "baseUrl": f"https://127.0.0.1:{port}/v1", "api": "openai-completions", "apiKey": "made-up-key", "models": [{"id": "test"}]}}}))
    (root / "settings.json").write_text(json.dumps({"enabledModels": ["relay/test", "vault/test"]}))
    master, slave = pty.openpty()
    proc = subprocess.Popen([sys.argv[1], "--no-session", "--tui-mode", "regular"], cwd=root, env=env, stdin=slave, stdout=slave, stderr=slave)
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

    try:
        expect(b"\x1b[7m \x1b[0m")
        # A misspelt name puts the provider first, not "Add a provider by address".
        send("/login\r")
        expect(b"Search:")
        send("antrhopic")
        expect("→ Anthropic / Claude".encode())
        send("\x1b")
        expect(b"\x1b[7m \x1b[0m")
        send("/provider custom\r")
        expect(b"Add a provider")
        send(f"127.0.0.1:{port}\r")
        expect(b"That is a web page")
        assert b"Typo checks the key" not in output, "asked for a key before trying the address"
        send("\x1b")
        expect(b"Add a provider")
        send("\x1b")
        expect(b"\x1b[7m \x1b[0m")
        # A key pasted one screen early is not shown, and the row that takes it is chosen.
        send("/login openrouter\r")
        expect(b"Use an API key")
        send("\x1b[200~sk-or-v1-pasted-too-early\x1b[201~")
        expect(b"That looks like a key.")
        send("\r")
        expect("API key · OpenRouter".encode())
        assert b"pasted-too-early" not in output, "the pasted key was shown"
        send("\x1b")
        expect(b"Use an API key")
        send("\x1b")
        expect(b"\x1b[7m \x1b[0m")

        # Commands that do not apply here are answered, not sent to a model.
        send("/d\r")
        expect(b"This needs FreePi. Run /free on.")
        send("/connect\r")
        expect(b"Add or remove keys with /provider.")
        send("/disconnect\r")
        expect(b"Add or remove keys with /provider.")

        # A key pasted as an address is refused and leaves the screen.
        send("/provider custom\r")
        expect(b"Add a provider")
        send("gsk_testAAAAAAAAAAAAAAAAAAAAAAAA\r")
        expect(b"That looks like an API key.")
        send("z")
        # What is typed next is alone in the field: the key was cleared.
        expect(b"z\x1b[7m")
        assert b"AAAz" not in output, "the refused key stayed in the field"
        send("\x1b")
        expect(b"\x1b[7m \x1b[0m")

        send("/provider\r")
        # "vault" has its key in models.json.
        expect(b"key in models.json")
        send("/Acme\r\r")
        expect(b"Provider options")
        send("\x1b[B\x1b[B\r")
        expect(b"Name \xc2\xb7 Acme")
        # Enter on the untouched field keeps the name and goes back.
        send("\r")
        expect(b"Provider options")
        send("\r")
        expect(b"Name \xc2\xb7 Acme")
        send("\x15gsk_testAAAAAAAAAAAAAAAAAAAAAAAA\r")
        expect(b"Type a name for the provider.")
        assert "gsk_" not in models.read_text(), "a key was saved as a name"
        send("\x15Studio box\r")
        expect(b"Renamed Acme to Studio box.")
        saved = json.loads(models.read_text())["providers"]
        assert list(saved) == ["acme", "relay", "vault"] and saved["acme"]["name"] == "Studio box" and saved["acme"]["models"][0]["id"] == "test", saved

        # Rename returned to the provider; Esc goes to the list, to correct the other one's address.
        expect(b"Provider options")
        send("\x1b")
        expect(b"Relay")
        send("/Relay\r\r")
        expect(b"Provider options")
        send("address\r")
        expect(b"Name \xc2\xb7 Relay")
        send("\x1b[B\r")
        expect(b"Address \xc2\xb7 Relay")
        send(f"\x15localhost:{port}\r")
        expect(b"Send your Relay key to")
        time.sleep(0.55)  # An Enter in the first half second is not an answer.
        send("\r")
        # Only a web page answers there, so saving it is a second, separate question.
        expect(b"Save this address anyway?")
        time.sleep(0.55)  # An Enter in the first half second is not an answer.
        send("\r")
        expect(b"Add a model by its ID")
        moved = json.loads(models.read_text())["providers"]["relay"]
        assert moved["baseUrl"] == f"http://localhost:{port}", moved
        assert moved["api"] == "anthropic-messages", ("correcting the address changed the API format", moved)

        # The same host and port without TLS would send the key readable by anyone on the way.
        send("\x1b")
        expect(b"Provider options")
        send("\x1b")
        expect(b"Vault")
        send("/Vault\r\r")
        expect(b"Provider options")
        send("address\r")
        expect(b"Name \xc2\xb7 Vault")
        send("\x1b[B\r")
        expect(b"Address \xc2\xb7 Vault")
        send(f"\x15http://127.0.0.1:{port}/v1\r")
        expect(b"Send your Vault key to")
        # No goes back to the address, still filled in, and from there to the options.
        send("\x1b")
        expect(b"Address \xc2\xb7 Vault")
        send("\x1b")
        expect(b"Provider options")
        assert json.loads(models.read_text())["providers"]["vault"]["baseUrl"].startswith("https:")

        # Renamed and removed without leaving its screen: the message has the new name.
        send("name\r")
        expect(b"Name \xc2\xb7 Vault")
        # Enter on the untouched field keeps the name and goes back.
        send("\r")
        expect(b"Provider options")
        send("\r")
        expect(b"Name \xc2\xb7 Vault")
        send("\x15Safe\r")
        expect(b"Renamed Vault to Safe.")
        send("remove\r")
        expect(b"Remove Safe?")
        time.sleep(0.55)  # An Enter in the first half second is not an answer.
        send("\r")
        expect(b"Removed Safe.")

        # Its favourite is gone from /model too.
        send("\x1b")
        expect(b"\x1b[7m \x1b[0m")
        start = len(output)
        send("/model\r")
        expect(b"Esc ")
        screen = bytes(output[start:])
        assert b"relay" in screen.lower() and b"vault" not in screen.lower(), screen[-3000:]
        send("\x1b")
    finally:
        proc.terminate()
        drain_wait(proc, 10, master)
        web.terminate()
        web.wait()
