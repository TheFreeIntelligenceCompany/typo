"""With nothing connected, a `!` command is still a shell command, not a message to connect for."""
from pty_helpers import drain_wait

import os
import pty
import select
import subprocess
import sys
import tempfile
import time

with tempfile.TemporaryDirectory() as folder:
    env = {"HOME": folder, "PI_CODING_AGENT_DIR": folder, "PATH": "/usr/bin:/bin", "TERM": "xterm"}
    master, slave = pty.openpty()
    proc = subprocess.Popen([sys.argv[1], "--no-session", "--offline", "--tui-mode", "regular"], cwd=folder, env=env, stdin=slave, stdout=slave, stderr=slave)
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

    try:
        expect(b"\x1b[7m \x1b[0m")
        os.write(master, b"!echo $((6*7))-from-the-shell\r")
        expect(b"42-from-the-shell")
        assert b"Connect a provider" not in output, "asked to connect before running a shell command"
    finally:
        proc.terminate()
        drain_wait(proc, 10, master)
