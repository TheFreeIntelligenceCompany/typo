"""TYPO_DEV_RELOAD=1: a rebuilt executable is switched to by itself, never over a draft."""
import os
import pty
import select
import shutil
import subprocess
import sys
import tempfile
import time

CURSOR = b"\x1b[7m \x1b[0m"


def start(folder, watch):
    home = os.path.join(folder, "home")
    os.makedirs(home)
    copy = os.path.join(folder, "typo")
    shutil.copy(sys.argv[1], copy)
    master, slave = pty.openpty()
    env = dict(os.environ, HOME=home, PI_CODING_AGENT_DIR=home, TMPDIR=folder, TYPO_OFFLINE="1")
    env.pop("TYPO_DEV_RELOAD", None)
    if watch:
        env["TYPO_DEV_RELOAD"] = "1"
    proc = subprocess.Popen([copy, "--no-session"], cwd=folder, env=env, stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)
    return proc, master, copy


def rebuild(copy):
    time.sleep(0.1)
    shutil.copy(sys.argv[1], copy + ".new")  # A new file, as `cargo build` leaves.
    os.replace(copy + ".new", copy)


def reader(master):
    pending = bytearray()

    def expect(marker, timeout=20):
        deadline = time.monotonic() + timeout
        while marker not in pending:
            assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], (marker, bytes(pending[-600:]))
            pending.extend(os.read(master, 16384))
        del pending[: pending.index(marker) + len(marker)]

    def absent(marker, seconds):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            if select.select([master], [], [], 0.2)[0]:
                pending.extend(os.read(master, 16384))
        assert marker not in pending, (marker, bytes(pending[-600:]))

    return expect, absent


def quit(proc, master, expect):
    os.write(master, b"/quit\r")
    deadline = time.monotonic() + 10
    while proc.poll() is None and time.monotonic() < deadline:
        if select.select([master], [], [], 0.1)[0]:
            try:
                os.read(master, 16384)
            except OSError:
                break
    assert proc.wait(timeout=5) == 0


with tempfile.TemporaryDirectory() as folder:
    # An empty prompt: the rebuild is picked up with no command typed.
    proc, master, copy = start(folder, True)
    expect, absent = reader(master)
    expect(CURSOR)
    rebuild(copy)
    expect(b"/reload found a new typo binary")
    expect(CURSOR)
    quit(proc, master, expect)

with tempfile.TemporaryDirectory() as folder:
    # A draft is never discarded; the reload waits until the prompt is empty.
    proc, master, copy = start(folder, True)
    expect, absent = reader(master)
    expect(CURSOR)
    os.write(master, b"keep this draft")
    expect(b"keep this draft")
    rebuild(copy)
    absent(b"/reload found a new typo binary", 4)
    os.write(master, b"\x15")  # Ctrl+U clears the draft.
    expect(b"/reload found a new typo binary")
    expect(CURSOR)
    quit(proc, master, expect)

with tempfile.TemporaryDirectory() as folder:
    # Without the setting nothing happens by itself.
    proc, master, copy = start(folder, False)
    expect, absent = reader(master)
    expect(CURSOR)
    rebuild(copy)
    absent(b"/reload found a new typo binary", 4)
    quit(proc, master, expect)
