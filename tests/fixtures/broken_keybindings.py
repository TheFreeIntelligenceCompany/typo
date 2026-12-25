"""A keybindings.json that cannot be read is named at start and by /reload."""
import os, pathlib, pty, select, subprocess, sys, tempfile, time

with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp).resolve()
    (root / "keybindings.json").write_text('{"app.clear": "ctrl+c",')
    (root / "settings.json").write_text('{"permissionMode":"ask"}')
    env = {"HOME": temp, "PATH": os.environ["PATH"], "PI_CODING_AGENT_DIR": temp, "PI_OFFLINE": "1", "TERM": "xterm-256color"}
    master, slave = pty.openpty()
    proc = subprocess.Popen([sys.argv[1], "--no-session"], env=env, cwd=root, stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)
    seen = bytearray()

    def expect(text):
        deadline = time.monotonic() + 30
        while text not in seen:
            assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], (text, bytes(seen[-1500:]))
            seen.extend(os.read(master, 32768))
        del seen[:]

    try:
        expect(b"keybindings.json error")
        os.write(master, b"/reload\r")
        expect(b"keybindings.json error")
    finally:
        proc.kill()
        proc.wait()
