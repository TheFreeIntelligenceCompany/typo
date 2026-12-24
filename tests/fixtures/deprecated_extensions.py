from pty_helpers import drain_wait

import os
import pathlib
import pty
import select
import subprocess
import sys
import tempfile
import termios

with tempfile.TemporaryDirectory() as temporary:
    root = pathlib.Path(temporary)
    agent = root / "agent"
    project = root / ".pi"
    for config in (agent, project):
        (config / "tools").mkdir(parents=True)
        (config / "hooks").mkdir()
        (config / "tools" / ".hidden").touch()
        (config / "tools" / "RG.EXE").touch()
    (project / "tools" / "custom.js").touch()

    env = dict(os.environ, PI_CODING_AGENT_DIR=str(agent), PI_OFFLINE="1", NO_COLOR="1")
    args = [sys.argv[1], "--offline", "--no-session", "--approve", "--tui-mode", "regular"]
    noninteractive = subprocess.run(
        args + ["--help"], cwd=root, env=env, capture_output=True, timeout=10, check=True
    )
    assert b"Press any key" not in noninteractive.stdout + noninteractive.stderr

    master, slave = pty.openpty()
    original = termios.tcgetattr(slave)
    with subprocess.Popen(args, cwd=root, env=env, stdin=slave, stdout=slave, stderr=slave) as child:
        try:
            output = bytearray()
            marker = b"Press any key to continue..."
            while marker not in output:
                assert select.select([master], [], [], 10)[0], bytes(output)
                output.extend(os.read(master, 4096))
            for expected in (
                b"Global hooks/",
                b"Project hooks/",
                b"Project tools/ directory contains custom tools",
            ):
                assert expected in output, bytes(output)
            assert b"Global tools/ directory contains custom tools" not in output
            assert not select.select([master], [], [], 0.15)[0], "startup did not wait"

            os.write(master, b"x")
            output.clear()
            while b"\x1b[7m \x1b[0m" not in output and b"0.0%/0 (auto-compact)" not in output:
                assert select.select([master], [], [], 10)[0], bytes(output)
                output.extend(os.read(master, 4096))
            os.write(master, b"/quit\r")
            assert drain_wait(child, 10, master) == 0
            input_flags = termios.ICANON | termios.ECHO | termios.ISIG
            assert termios.tcgetattr(slave)[3] & input_flags == original[3] & input_flags
        finally:
            if child.poll() is None:
                child.kill()
            os.close(master)
            os.close(slave)
