"""/resume must not delete a session another Typo is working in."""
import json, os, pathlib, pty, select, subprocess, sys, tempfile, time

with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp).resolve()
    sessions = root / "sessions"
    sessions.mkdir()
    old = sessions / "old.jsonl"
    old.write_text("".join(json.dumps(e) + "\n" for e in [
        dict(type="session", version=3, id="old", cwd=str(root), timestamp="2026-01-01T00:00:00Z"),
        dict(type="message", id="a", parentId=None, message=dict(role="user", content="worked on elsewhere")),
    ]))
    env = dict(HOME=str(root), PI_CODING_AGENT_DIR=str(root), PATH="/usr/bin:/bin", TERM="xterm-256color", ANTHROPIC_API_KEY="test-123")
    procs = []

    def start(*args):
        master, slave = pty.openpty()
        procs.append(subprocess.Popen([sys.argv[1], "--offline", "--session-dir", str(sessions), *args],
                                      env=env, cwd=root, stdin=slave, stdout=slave, stderr=slave, start_new_session=True))
        return master

    seen = {}

    def until(master, marker, timeout=30):
        buf = seen.setdefault(master, bytearray())
        deadline = time.monotonic() + timeout
        while marker not in buf:
            assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], (marker, buf[-2000:])
            buf.extend(os.read(master, 32768))
        del buf[:]

    try:
        first = start("--session", str(old))
        until(first, b"worked on elsewhere")
        os.write(first, b"!touch started; sleep 20\r")
        deadline = time.monotonic() + 20
        while not (root / "started").exists():
            assert time.monotonic() < deadline, "the first Typo never started working"
            if select.select([first], [], [], 0.1)[0]:
                os.read(first, 32768)
        second = start("--resume")
        until(second, b"Esc cancel")
        os.write(second, b"\x04")
        until(second, b"Another Typo is working in this session")
        assert old.exists(), "the session was deleted"
    finally:
        for proc in procs:
            # The shell of the `!` command is in its own group; Typo stops it on SIGTERM.
            proc.terminate()
        for proc in procs:
            try:
                proc.wait(10)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
