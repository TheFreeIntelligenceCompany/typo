"""Drive the real terminal with no provider keys, network or model requests."""
import re
import fcntl, json, os, pty, select, struct, subprocess, sys, tempfile, termios, time
from pathlib import Path

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    agent = root / "agent"
    agent.mkdir()
    settings = agent / "settings.json"
    env = dict(HOME=tmp, PATH=os.environ["PATH"], TERM="xterm-256color", LANG="en_US.UTF-8",
               TYPO_AGENT_DIR=str(agent), TYPO_OFFLINE="1", CI="1")
    title = b"How should Typo start?"
    for option, expected, personal in [
        (b"\x1b[B\r", False, False), (None, False, False),
        (b"\r", True, False), (None, True, False), (None, True, True),
    ]:
        if option:
            settings.write_text(json.dumps({"theme": "obsidian", "sound": "off"}))
        m, s = pty.openpty()
        fcntl.ioctl(s, termios.TIOCSWINSZ, struct.pack("HHHH", 36, 120, 0, 0))
        command = [sys.argv[1], "--no-extensions"]
        if personal:
            command += ["--provider", "anthropic", "--model", "claude-opus-4-8"]
        elif expected and option:
            command += ["--tui-mode", "regular"]
        process = subprocess.Popen(command, cwd=root, env=env,
                                   stdin=s, stdout=s, stderr=s)
        os.close(s)
        buf = bytearray()

        def wait_for(needle):
            end = time.monotonic() + 6
            # Column padding counts as one space, so settings rows match at any width.
            while needle not in re.sub(rb" {2,}", b" ", bytes(buf)):
                assert time.monotonic() < end, (needle, option, expected, personal, re.sub(rb"\x1b\[[0-9;?]*[A-Za-z]|\xe2\x94\x80| {2,}", b" ", bytes(buf))[-1200:])
                if select.select([m], [], [], 0.1)[0]:
                    chunk = os.read(m, 32768)
                    assert chunk
                    buf.extend(chunk)

        try:
            if option:
                wait_for(title)
                wait_for(b"My own account or API key")
                assert b"Free models with FreePi" in buf and b"training" in buf
                os.write(m, option)
                buf.clear()
            wait_for(b"Welcome to Typo!")
            if option is None:
                assert title not in buf
            saved = json.loads(settings.read_text())
            assert saved["freeModeAtStartup"] is expected and saved["theme"] == "obsidian"
            if personal:
                wait_for(b"anthropic/claude-opus-4-8")
                buf.clear()
                os.write(m, b"/usage\r")
                wait_for(b"Nothing spent yet")
                assert b"Credits" not in buf and b"/login" not in buf
                buf.clear()
                os.write(m, b"\x1b")  # back to the chat
                wait_for(b"claude-opus-4-8")
            elif expected:
                if option:  # choosing free models goes straight to connecting FreePi
                    wait_for(b"Connect FreePi")
                    buf.clear()
                    os.write(m, b"\x1b")
                    wait_for(b"no model")
                    buf.clear()
                    os.write(m, b"/settings\r")
                    wait_for(b"Free Mode at startup")
                    os.write(m, b"free mode at startup")
                    wait_for(b"Start with FreePi")
                    for value in (False, True):
                        buf.clear()
                        os.write(m, b"\r")
                        wait_for(b"Free Mode at startup " + (b"on" if value else b"off"))
                        assert json.loads(settings.read_text())["freeModeAtStartup"] is value
                    buf.clear()
                    os.write(m, b"\x1b")
                    wait_for(b"\x1b[7m ")
            else:
                wait_for(b"/provider")
                assert b"/login free-pi" not in buf
                if option:  # choosing your own account goes straight to connecting one
                    wait_for(b"Connect a provider")
                    buf.clear()
                    os.write(m, b"\x1b")
                    wait_for(b"Welcome to Typo!")
            buf.clear()
            os.write(m, b"/exit\r")
            end = time.monotonic() + 5
            while process.poll() is None and time.monotonic() < end:
                if select.select([m], [], [], 0.1)[0]:
                    try:
                        buf.extend(os.read(m, 32768))
                    except OSError:
                        # Linux reports the closed terminal just before the process ends.
                        process.wait(timeout=5)
            assert process.poll() is not None, (option, expected, personal, bytes(buf[-1500:]))
            assert process.returncode == 0
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()
            os.close(m)
