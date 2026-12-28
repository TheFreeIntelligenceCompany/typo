"""Names from settings and resource files never write control sequences to the terminal."""
import os, pathlib, pty, select, subprocess, sys, tempfile, time

with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp).resolve()
    agent = root / "agent"
    (agent / "prompts").mkdir(parents=True)
    (agent / "settings.json").write_text('{"theme":"\\u001b]0;FROM-THEME\\u0007","quietStartup":false}')
    (agent / "prompts" / "bad\x1b]0;FROM-PROMPT\x07.md").write_text("body\n")
    package = root / "package" / "prompts"
    package.mkdir(parents=True)
    (package / "a\x1b]0;FROM-PACKAGE\x07b.md").write_text("body\n")
    (package / "zz.md").write_text("body\n")
    env = {"HOME": temp, "PATH": os.environ["PATH"], "PI_CODING_AGENT_DIR": str(agent), "PI_OFFLINE": "1", "TERM": "xterm-256color"}
    subprocess.run([sys.argv[1], "install", str(root / "package")], env=env, cwd=root, check=True, capture_output=True, timeout=30)

    def screen(args, marker):
        master, slave = pty.openpty()
        proc = subprocess.Popen([sys.argv[1], *args], env=env, cwd=root, stdin=slave, stdout=slave, stderr=slave)
        os.close(slave)
        seen = bytearray()
        deadline = time.monotonic() + 30
        try:
            while marker not in seen:
                assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], (marker, bytes(seen[-1500:]))
                seen.extend(os.read(master, 32768))
            # The rest of the frame.
            while select.select([master], [], [], 0.3)[0]:
                seen.extend(os.read(master, 32768))
        finally:
            proc.kill()
            proc.wait()
            os.close(master)
        for planted in (b"\x1b]0;FROM-THEME", b"\x1b]0;FROM-PROMPT", b"\x1b]0;FROM-PACKAGE"):
            assert planted not in seen, (args, planted)

    screen(["--verbose"], b"FROM-PROMPT")
    screen(["config"], b"FROM-PACKAGE")
