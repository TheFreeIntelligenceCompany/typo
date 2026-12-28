"""TIMP commands and its /login entry exist only when asked for with --timp."""
import os, pty, select, subprocess, sys, tempfile, time

for flag, keys, wanted in (
    ([], b"/keeper\r", "Unknown command"),
    (["--timp"], b"/wall", "→ wallet"),
    (["--timp"], b"/login tim", "→ timp"),
):
    with tempfile.TemporaryDirectory() as folder:
        master, slave = pty.openpty()
        child = subprocess.Popen(
            [sys.argv[1], "--no-session", "--offline", "--tui-mode", "regular", *flag],
            cwd=folder, stdin=slave, stdout=slave, stderr=slave,
            env={"PATH": os.environ["PATH"], "HOME": folder, "PI_CODING_AGENT_DIR": folder})
        os.close(slave)
        buf = b""
        def expect(text):
            global buf
            end = time.monotonic() + 60
            while text.encode() not in buf:
                left = end - time.monotonic()
                assert left > 0 and select.select([master], [], [], left)[0], (flag, keys, text, buf[-1200:])
                buf += os.read(master, 32768)
            buf = buf.split(text.encode(), 1)[1]
        try:
            expect("\x1b[7m \x1b[0m")
            os.write(master, keys)
            expect(wanted)
            if keys == b"/login tim":
                # A blank token must leave TIMP's model ready to use.
                os.write(master, b"p\r")
                expect("Connect TIMP")
                os.write(master, b"\r")
                expect("Selected Jaython/Qwen4-35B-A3B-FP8-Uncensored")
        finally:
            child.kill()
            child.wait()
            os.close(master)
