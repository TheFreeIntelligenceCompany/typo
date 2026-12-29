"""Verify SIGTERM/SIGHUP graceful shutdown at the interactive PTY editor.

Upstream mapping: packages/coding-agent/test/suite/regressions/
5724-sigterm-signal-exit.test.ts (handlers stay registered until async
cleanup finishes) and InteractiveMode.registerSignalHandlers/shutdown:
dispose (session_shutdown) runs before terminal restore, then exit 0.
Also covers shell child termination by signal and by Ctrl+C byte, resize,
bracketed paste, raw-mode restoration and alt-screen leave flushing.
"""
import fcntl
import os
import pathlib
import pty
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time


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

EXT = """import {writeFileSync} from "node:fs";
export default pi => pi.on("session_shutdown", e => writeFileSync(process.env.SHUTDOWN_MARKER, e.reason));
"""


def read_available(master, pending, timeout=0.2):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if not select.select([master], [], [], max(0, deadline - time.monotonic()))[0]:
            break
        try:
            chunk = os.read(master, 16384)
        except OSError:
            break
        if not chunk:
            break
        pending.extend(chunk)


def send_paste(master, data, pending):
    # Darwin PTYs have bounded buffers in both directions. An emulator
    # continues reading repaints while it delivers a long clipboard write.
    deadline = time.monotonic() + 10
    remaining = memoryview(data)
    os.set_blocking(master, False)
    try:
        while remaining:
            timeout = deadline - time.monotonic()
            assert timeout > 0, "terminal did not accept paste"
            readable, writable, _ = select.select([master], [master], [], timeout)
            if readable:
                pending.extend(os.read(master, 65536))
            if writable:
                try:
                    remaining = remaining[os.write(master, remaining):]
                except BlockingIOError:
                    pass
    finally:
        os.set_blocking(master, True)


def wait_idle(master, pending, proc, timeout=30):
    deadline = time.monotonic() + timeout
    last, stable = -1, 0
    while time.monotonic() < deadline:
        read_available(master, pending, 0.3)
        if len(pending) == last:
            stable += 1
            if stable >= 3 and pending:
                return
        else:
            stable = 0
        last = len(pending)
        assert proc.poll() is None, bytes(pending[-2000:])
    raise AssertionError(bytes(pending[-2000:]))


def finish(master, pending, proc, timeout=5):
    """Wait for exit while reading. A pseudoterminal holds very little (macOS
    least of all), so the last frame and the restore sequences block typo
    until somebody takes them."""
    deadline = time.monotonic() + timeout
    while proc.poll() is None and time.monotonic() < deadline:
        read_available(master, pending, 0.1)
    return proc.wait(timeout=max(0, deadline - time.monotonic()))


def sleeper_command(root):
    name = "pi-sleeper-" + root.name
    (root / name).symlink_to("/bin/sleep")
    return "./" + name + " 47"


def sleep_pids(token):
    out = subprocess.run(["pgrep", "-f", token], capture_output=True, text=True).stdout.split()
    return [p for p in out if int(p) != os.getpid()]


def start(root):
    (root / "ext.mjs").write_text(EXT)
    env = dict(_inherited(), HOME=str(root), PI_CODING_AGENT_DIR=str(root),
               SHUTDOWN_MARKER=str(root / "closed"), PI_OFFLINE="1")
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
    original = termios.tcgetattr(slave)
    proc = subprocess.Popen([sys.argv[1], "--no-session", "-e", str(root / "ext.mjs")],
                            env=env, cwd=str(root), stdin=slave, stdout=slave, stderr=slave)
    pending = bytearray()
    wait_idle(master, pending, proc)
    return proc, master, slave, original, pending


def assert_restored(slave, original):
    restored = termios.tcgetattr(slave)
    mask = lambda t: [t[0], t[1], t[2], t[3] & ~getattr(termios, "PENDIN", 0), t[4], t[5], t[6]]
    assert mask(restored) == mask(original), (restored, original)


for sig in (signal.SIGTERM, signal.SIGHUP):
    with tempfile.TemporaryDirectory() as tmp:
        root = pathlib.Path(tmp)
        proc, master, slave, original, pending = start(root)
        try:
            proc.send_signal(sig)
            assert finish(master, pending, proc) == 0, (sig, proc.returncode)
            read_available(master, pending, 0.3)
            assert (root / "closed").read_text() == "quit", sig
            assert b"\x1b[?1049l" in pending and b"\x1b[?2004l" in pending, (sig, bytes(pending[-500:]))
            assert_restored(slave, original)
        finally:
            if proc.poll() is None:
                proc.kill(); proc.wait()
            os.close(master); os.close(slave)

# SIGTERM during a user shell command reaps the shell's process group.
with tempfile.TemporaryDirectory() as tmp:
    root = pathlib.Path(tmp)
    proc, master, slave, original, pending = start(root)
    try:
        token = sleeper_command(root)
        os.write(master, ("!" + token + "\r").encode())
        deadline = time.monotonic() + 10
        while not sleep_pids(token):
            assert time.monotonic() < deadline
            read_available(master, pending, 0.2)
        proc.send_signal(signal.SIGTERM)
        assert finish(master, pending, proc) == 0
        time.sleep(0.3)
        assert sleep_pids(token) == []
        assert (root / "closed").read_text() == "quit"
        assert_restored(slave, original)
    finally:
        if proc.poll() is None:
            proc.kill(); proc.wait()
        for pid in sleep_pids(token):
            try: os.kill(int(pid), signal.SIGKILL)
            except ProcessLookupError: pass
        os.close(master); os.close(slave)

# Exercise shell input and cancel with Escape if still active. Resize and paste keep the
# editor alive; a double Ctrl+C then exits with the terminal restored.
with tempfile.TemporaryDirectory() as tmp:
    root = pathlib.Path(tmp)
    proc, master, slave, original, pending = start(root)
    try:
        token = sleeper_command(root)
        os.write(master, ("!" + token + "\r").encode())
        deadline = time.monotonic() + 10
        while not sleep_pids(token):
            assert time.monotonic() < deadline
            read_available(master, pending, 0.2)
        os.write(master, b"\x03")
        deadline = time.monotonic() + 10
        read_available(master, pending, 0.4)
        if sleep_pids(token):
            os.write(master, b"\x1b")
        while sleep_pids(token):
            assert time.monotonic() < deadline, bytes(pending[-1000:])
            read_available(master, pending, 0.2)
        time.sleep(0.3)
        assert sleep_pids(token) == []
        pasted = "original " * 200
        send_paste(master, b"\x1b[200~" + pasted.encode() + b"\x1b[201~", pending)
        wait_idle(master, pending, proc, timeout=10)
        assert b"[paste #" in pending, bytes(pending[-1000:])
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 10, 30, 0, 0))
        wait_idle(master, pending, proc, timeout=10)
        assert proc.poll() is None
        os.write(master, b"\x03\x03")
        assert finish(master, pending, proc) == 0
        assert (root / "closed").read_text() == "quit"
        assert_restored(slave, original)
    finally:
        if proc.poll() is None:
            proc.kill(); proc.wait()
        for pid in sleep_pids(token):
            try: os.kill(int(pid), signal.SIGKILL)
            except ProcessLookupError: pass
        os.close(master); os.close(slave)

print("terminal signal fixture ok")
