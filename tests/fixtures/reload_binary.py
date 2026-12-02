"""`/reload` switches to a newer build on disk, and only then."""
import os
import pty
import select
import shutil
import subprocess
import sys
import tempfile
import time

CURSOR = b"\x1b[7m \x1b[0m"

with tempfile.TemporaryDirectory() as folder:
    home = os.path.join(folder, "home")
    os.makedirs(home)
    copy = os.path.join(folder, "typo")
    shutil.copy(sys.argv[1], copy)
    master, slave = pty.openpty()
    env = dict(os.environ, HOME=home, PI_CODING_AGENT_DIR=home, TMPDIR=folder, TYPO_OFFLINE="1")
    proc = subprocess.Popen([copy, "--no-session"], cwd=folder, env=env, stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)
    pending = bytearray()

    def expect(marker, timeout=20):
        deadline = time.monotonic() + timeout
        while marker not in pending:
            assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], (marker, bytes(pending[-600:]))
            pending.extend(os.read(master, 16384))
        del pending[: pending.index(marker) + len(marker)]

    expect(CURSOR)
    os.write(master, b"/reload\r")
    expect(b"Reloaded keybindings")  # Nothing changed on disk: a normal resource reload.
    expect(CURSOR)
    time.sleep(0.1)
    shutil.copy(sys.argv[1], copy + ".new")  # A new file, as `cargo build` or an installer leaves.
    os.replace(copy + ".new", copy)
    os.write(master, b"/reload\r")
    expect(b"/reload found a new typo binary")
    expect(CURSOR)
    os.write(master, b"/quit\r")
    deadline = time.monotonic() + 10
    while proc.poll() is None and time.monotonic() < deadline:
        if select.select([master], [], [], 0.1)[0]:
            try:
                os.read(master, 16384)
            except OSError:
                break
    assert proc.wait(timeout=5) == 0
