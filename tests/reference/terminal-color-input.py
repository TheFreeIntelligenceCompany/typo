#!/usr/bin/env python3
"""Compare which terminal color replies reach onTerminalInput before and after DA1."""
import json
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import tempfile
import time

from pty_cells import base_env


def compare(binary, mode):
    with tempfile.TemporaryDirectory(prefix="pi-color-input-") as directory:
        root = Path(directory)
        extension = root / "input.mjs"
        extension.write_text("""
import {appendFileSync} from "node:fs";
export default function(pi) {
    pi.on("session_start", (_, ctx) => {
        appendFileSync("started", "1");
        ctx.ui.onTerminalInput(data => { appendFileSync("inputs", JSON.stringify(data) + "\\n"); });
    });
}
""")
        master, slave = pty.openpty()
        try:
            child = subprocess.Popen([binary, "--offline", "--approve", "--no-session", "--tui-mode", mode, "-e", extension],
                                     cwd=root, env=base_env(root, {"PI_CODING_AGENT_DIR": str(root / "agent")}),
                                     stdin=slave, stdout=slave, stderr=slave)
        finally:
            os.close(slave)
        output = bytearray()

        def wait_for(check):
            end = time.monotonic() + 20
            while not check():
                if child.poll() is not None or time.monotonic() >= end:
                    raise AssertionError((binary, mode, bytes(output[-500:])))
                if select.select([master], [], [], 0.05)[0]:
                    output.extend(os.read(master, 65536))

        try:
            wait_for(lambda: b"\x1b]11;?" in output and (root / "started").exists())
            before, after = "\x1b]11;before\x07", "\x1b]11;after\x07"
            log = root / "inputs"
            def send_phase(data, marker):
                os.write(master, (data + marker).encode())
                wait_for(lambda: log.is_file() and json.dumps(marker) in log.read_text().splitlines())

            send_phase(before, "p")
            send_phase("\x1b[?1;2c", "q")
            send_phase("\x1b[?1;2c", "r")
            send_phase(after, "s")
            inputs = [json.loads(line) for line in log.read_text().splitlines()]
            replies = [value for value in inputs if value in (before, after)]
            assert replies == [after], (binary, mode, inputs)
            print(binary, mode, "only the post-DA1 color reply reached the extension", flush=True)
        finally:
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(5)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()
            os.close(master)


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("usage: terminal-color-input.py OFFICIAL_PI RUST_PI")
    for program in sys.argv[1:]:
        for mode in ("regular", "fullscreen"):
            compare(Path(program).resolve(), mode)
