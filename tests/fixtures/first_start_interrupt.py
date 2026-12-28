"""Ctrl+C on each first-start question leaves Typo and saves no answer. No keys, no network."""
import fcntl, json, os, pty, select, struct, subprocess, sys, tempfile, termios, time
from pathlib import Path

QUESTIONS = [b"How should Typo start?", b"Trust this folder?", b"Theme", b"What may Typo do without asking?"]

# Press Esc on the questions before `stop`, then Ctrl+C: the legacy byte, or the Kitty form.
for stop, ctrl_c in [(0, b"\x03"), (1, b"\x1b[99;5u"), (2, b"\x03"), (3, b"\x03")]:
    with tempfile.TemporaryDirectory() as tmp:
        root, agent = Path(tmp) / "project", Path(tmp) / "agent"
        (root / ".pi").mkdir(parents=True)
        agent.mkdir()
        (root / ".pi" / "settings.json").write_text("{}")
        (root / "AGENTS.md").write_text("Be brief.\n")
        env = dict(HOME=tmp, PATH=os.environ["PATH"], TERM="xterm-256color", LANG="en_US.UTF-8",
                   TYPO_AGENT_DIR=str(agent), CI="1")
        m, s = pty.openpty()
        fcntl.ioctl(s, termios.TIOCSWINSZ, struct.pack("HHHH", 36, 120, 0, 0))
        process = subprocess.Popen([sys.argv[1], "--no-extensions"], cwd=root, env=env,
                                   stdin=s, stdout=s, stderr=s, start_new_session=True)
        os.close(s)
        buf = bytearray()

        def read():
            if select.select([m], [], [], 0.1)[0]:
                try:
                    buf.extend(os.read(m, 32768))
                except OSError:
                    process.wait(timeout=5)

        def wait_for(needle):
            end = time.monotonic() + 10
            while needle not in buf:
                assert time.monotonic() < end and process.poll() is None, (stop, needle, bytes(buf[-1500:]))
                read()

        try:
            for number, question in enumerate(QUESTIONS[: stop + 1]):
                wait_for(question)
                buf.clear()
                os.write(m, ctrl_c if number == stop else b"\x1b")
            end = time.monotonic() + 10
            while process.poll() is None:
                assert time.monotonic() < end, ("did not exit", stop, bytes(buf[-1500:]))
                read()
            read()
            assert process.returncode == 0, (stop, process.returncode, bytes(buf[-1500:]))
            for later in QUESTIONS[stop + 1:]:
                assert later not in buf, (stop, later)
            path = agent / "settings.json"
            settings = json.loads(path.read_text()) if path.exists() else {}
            unanswered = ["freeModeAtStartup", "theme", "permissionMode"]
            if stop == 3:  # the theme question was answered with Esc, which saves the default
                unanswered.remove("theme")
            assert not set(unanswered) & set(settings), (stop, settings)
            assert not (agent / "trust.json").exists(), stop
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()
            os.close(m)
