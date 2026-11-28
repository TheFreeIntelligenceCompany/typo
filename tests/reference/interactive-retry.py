"""Compare the retry countdown, cancellation and subsequent prompt in a real terminal."""
import argparse
import json
import os
import re
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from pty_cells import Pty, base_env


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.requests.append(body)
        if "resume-fixture" in json.dumps(body["messages"]):
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.end_headers()
            chunk = {"choices": [{"index": 0, "delta": {"role": "assistant", "content": "TURN_OK"},
                                  "finish_reason": "stop"}]}
            self.wfile.write(f"data: {json.dumps(chunk)}\n\ndata: [DONE]\n\n".encode())
        else:
            self.send_response(503)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b'{"error":{"message":"Service unavailable"}}')


def wait_screen(term, pattern, timeout=6):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        term.read_some(0.05)
        lines = ["".join(cell.text for cell in row) for row in term.screen.grid]
        if any(re.search(pattern, line, re.I) for line in lines):
            return
    raise AssertionError(f"{pattern!r} missing from visible screen: " + "\n".join(lines))


def wait_cursor(term, text, offset, timeout=4):
    """Wait until the hardware cursor sits `offset` characters into `text`."""
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        term.read_some(0.05)
        for index, row in enumerate(term.screen.grid):
            line = "".join(cell.text for cell in row)
            if text in line:
                expected = line.index(text) + offset
                if term.screen.row == index and term.screen.col == expected:
                    return
                break
    lines = ["".join(cell.text for cell in row) for row in term.screen.grid]
    raise AssertionError(
        f"cursor not at {offset} in {text!r} (row {term.screen.row} col {term.screen.col}): "
        + "\n".join(lines))


def check(binary, mode, remap=False):
    with tempfile.TemporaryDirectory(prefix="pi-retry-") as directory, \
            ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server:
        root = Path(directory)
        server.requests = []
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        provider = {"baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
                    "api": "openai-completions", "apiKey": "fixture", "models": [{"id": "local"}]}
        (root / "models.json").write_text(json.dumps({"providers": {"fixture": provider}}))
        retry = {"baseDelayMs": 3000, "maxRetries": 2, "provider": {"maxRetries": 0}}
        (root / "settings.json").write_text(json.dumps({"retry": retry}))
        if remap:
            (root / "keybindings.json").write_text(json.dumps({"app.interrupt": ["f4", "alt+i"]}))
        cancel_key = b"\x1bOS" if remap else b"\x1b"
        cancel_label = ("f4/option+i" if sys.platform == "darwin" else "f4/alt+i") if remap else "escape"
        term = Pty(binary, ["--offline", "--no-session", "--provider", "fixture", "--model",
                            "local", "--tui-mode", mode], base_env(root), directory, width=115)
        try:
            wait_screen(term, "─{20}")
            os.write(term.master, b"initial\r")
            for seconds in (3, 2):
                wait_screen(term, rf"Retrying \(1/2\) in {seconds}s\.\.\. \({re.escape(cancel_label)} to cancel\)")
            # The draft typed during the countdown survives the cancelled retry.
            os.write(term.master, b"resume-fixture")
            for _ in range(3):
                os.write(term.master, b"\x1b[D")
            os.write(term.master, cancel_key)
            wait_screen(term, r"Retry failed after 1 attempts: Retry cancelled", timeout=3)
            # Escape cancels only the backoff: draft and cursor stay put.
            wait_cursor(term, "resume-fixture", len("resume-fixture") - 3)
            for _ in range(3):
                os.write(term.master, b"\x1b[C")
            wait_cursor(term, "resume-fixture", len("resume-fixture"))
            os.write(term.master, b"\r")
            wait_screen(term, "TURN_OK")
            assert len(server.requests) == 2, f"{len(server.requests)} calls after cancellation and next turn"
        finally:
            term.close()
            server.shutdown()
            thread.join()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    binary = str(parser.parse_args().binary.resolve(strict=True))
    failures = []
    for mode in ("regular", "fullscreen"):
        for remap in (False, True):
            label = "remapped" if remap else "default"
            try:
                check(binary, mode, remap)
                print(f"{mode} {label} interrupt, countdown, cursor and next prompt passed", flush=True)
            except AssertionError as error:
                failures.append(f"{mode} {label}: {error}")
    if failures:
        raise SystemExit("\n".join(failures))
