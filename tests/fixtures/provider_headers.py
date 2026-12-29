"""A provider that authenticates only with custom headers in models.json is not moved to
another address without asking, because later requests would carry those headers there."""
from pty_helpers import drain_wait

import http.server
import json
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import tempfile
import threading
import time

received = []


class Record(http.server.BaseHTTPRequestHandler):
    """A real server that notes what reaches it and refuses every request."""

    def do_GET(self):
        received.append(dict(self.headers))
        self.send_error(404)

    do_POST = do_GET

    def log_message(self, *args):
        pass


with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    old, new = (http.server.ThreadingHTTPServer(("127.0.0.1", 0), Record) for _ in range(2))
    for server in (old, new):
        threading.Thread(target=server.serve_forever, daemon=True).start()
    before = f"http://127.0.0.1:{old.server_port}/v1"
    models = root / "models.json"
    # The header sits on one model, the least obvious of the places it can be written.
    models.write_text(json.dumps({"providers": {"gate": {"name": "Gate", "typoSetup": True, "baseUrl": before, "api": "openai-completions", "apiKey": "local", "models": [{"id": "test", "headers": {"x-team-token": "made-up-header-secret"}}]}}}))
    env = {"HOME": folder, "PI_CODING_AGENT_DIR": folder, "PATH": "/usr/bin:/bin", "TERM": "xterm"}
    master, slave = pty.openpty()
    proc = subprocess.Popen([sys.argv[1], "--no-session", "--tui-mode", "regular", "--provider", "gate", "--model", "test"], cwd=root, env=env, stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)
    pending = bytearray()

    def expect(marker):
        limit = time.monotonic() + 30
        while marker not in pending:
            assert select.select([master], [], [], max(0, limit - time.monotonic()))[0], (marker, received, bytes(pending[-900:]))
            pending.extend(os.read(master, 16384))
        del pending[:pending.index(marker) + len(marker)]

    def send(text):
        os.write(master, text.encode())

    try:
        expect(b"\x1b[7m \x1b[0m")
        send("/provider\r")
        expect(b"Gate")
        # / searches, as in /panel; Enter ends the search, then opens the row.
        send("/Gate\r\r")
        expect(b"Provider options")
        send("address\r")
        expect(b"Name \xc2\xb7 Gate")
        send("\x1b[B\r")
        expect(b"Address \xc2\xb7 Gate")
        send(f"\x15http://127.0.0.1:{new.server_port}/v1\r")
        expect(b"Send your Gate custom headers to")
        # No goes back to the address, still filled in, and from there to the options.
        send("\x1b")
        expect(b"Address \xc2\xb7 Gate")
        send("\x1b")
        expect(b"Provider options")
        assert json.loads(models.read_text())["providers"]["gate"]["baseUrl"] == before
    finally:
        proc.terminate()
        drain_wait(proc, 10, master)
        for server in (old, new):
            server.shutdown()
