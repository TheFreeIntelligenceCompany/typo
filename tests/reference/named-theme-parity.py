#!/usr/bin/env python3
"""Compare the foreground of submitted user messages under Pi's named themes."""
import runpy
import sys
import tempfile
import threading
import time
from http.server import ThreadingHTTPServer
from pathlib import Path

from pty_cells import Pty, base_env

footer = runpy.run_path(str(Path(__file__).with_name("footer-parity.py")))


def wait_text(terminal, text):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        terminal.read_some(0.05)
        if any(text in row["text"] for row in terminal.screen.snapshot()):
            return
    raise AssertionError((text, [row["text"] for row in terminal.screen.snapshot() if row["text"]]))


def foreground(binary, theme, root, url):
    agent = root / "agent"
    footer["write_config"](agent, url)
    env = base_env(root, {"PI_CODING_AGENT_DIR": str(agent), "NO_COLOR": "1", "COLORTERM": "truecolor"})
    terminal = Pty(binary, ["--offline", "--no-session", "--approve", "--use-theme", theme],
                   env, str(root), 100, 32)
    marker = "named-theme-marker"
    try:
        wait_text(terminal, "echo-a")
        terminal.send(marker.encode())
        wait_text(terminal, marker)
        terminal.send(b"\r")
        wait_text(terminal, "ECHO:" + marker)
        for row in terminal.screen.snapshot():
            if row["text"].strip() == marker:
                index = row["text"].index(marker)
                return next(run["fg"] for run in row["runs"] if run["start"] <= index < run["end"])
        raise AssertionError(f"{binary}: submitted message not visible under {theme}")
    finally:
        terminal.close()


def main():
    if len(sys.argv) != 3:
        sys.exit("usage: named-theme-parity.py OFFICIAL RUST")
    with ThreadingHTTPServer(("127.0.0.1", 0), footer["Mock"]) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        url = f"http://127.0.0.1:{server.server_port}/v1"
        try:
            expected = {}
            for binary in map(Path, sys.argv[1:]):
                colors = {}
                for theme in ("dark", "light"):
                    with tempfile.TemporaryDirectory() as workspace:
                        colors[theme] = foreground(binary.resolve(), theme, Path(workspace), url)
                assert colors["dark"] != colors["light"], (binary, colors)
                if expected:
                    assert colors == expected, (binary, colors, expected)
                expected = colors
                print(binary, colors, flush=True)
        finally:
            server.shutdown()


if __name__ == "__main__":
    main()
