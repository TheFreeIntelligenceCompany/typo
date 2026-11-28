"""Verify Pi's mid-turn Esc and Ctrl+C behavior using a held loopback response."""
import argparse
import json
import os
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from pty_cells import Pty, base_env


class HeldResponse(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        self.rfile.read(int(self.headers["Content-Length"]))
        self.server.requests += 1
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        try:
            self.chunk("BEGIN_STREAM", None)
            self.server.started.set()
            if self.server.release.wait(30):
                self.chunk("END_STREAM", "stop")
                self.wfile.write(b"data: [DONE]\n\n")
        except OSError:
            pass  # An aborted client can close the socket before the fixture releases it.

    def chunk(self, text, reason):
        data = {"choices": [{"index": 0, "delta": {"role": "assistant", "content": text},
                             "finish_reason": reason}]}
        self.wfile.write(f"data: {json.dumps(data)}\n\n".encode())
        self.wfile.flush()


def wait(term, predicate, timeout=8):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        term.read_some(0.05)
        if predicate():
            return True
    return False


def check(exe, key, mode):
    with tempfile.TemporaryDirectory(prefix="pi-active-input-") as directory, \
            ThreadingHTTPServer(("127.0.0.1", 0), HeldResponse) as server:
        root = Path(directory)
        server.started, server.release = threading.Event(), threading.Event()
        server.requests = 0
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        extension = root / "observe.mjs"
        stops = root / "stops.jsonl"
        extension.write_text('''import {appendFileSync} from "node:fs";
export default pi => pi.on("agent_end", event => {
    const answer = event.messages.filter(m => m.role === "assistant").at(-1);
    appendFileSync(process.env.PI_TEST_STOPS, JSON.stringify(answer?.stopReason) + "\\n");
});''')
        provider = {"baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
                    "api": "openai-completions", "apiKey": "fixture",
                    "models": [{"id": "local", "name": "Local"}]}
        (root / "models.json").write_text(json.dumps({"providers": {"fixture": provider}}))
        term = Pty(exe, ["--offline", "--no-session", "--provider", "fixture", "--model",
                         "local", "-e", str(extension), "--tui-mode", mode],
                   base_env(root, {"PI_TEST_STOPS": str(stops)}), directory)
        try:
            assert wait(term, lambda: ("─" * 20).encode() in term.raw), "editor never opened"
            os.write(term.master, b"initial\r")
            assert wait(term, server.started.is_set), "provider never received initial turn"
            os.write(term.master, b"VISIBLE_DRAFT")

            def draft_visible():
                return any("VISIBLE_DRAFT" in "".join(cell.text for cell in row)
                           for row in term.screen.grid)

            displayed = wait(term, draft_visible, 2)
            os.write(term.master, b"\x1b" if key == "Esc" else b"\x03")
            if key == "Esc":
                wait(term, stops.exists, 4)
            else:
                wait(term, lambda: not draft_visible(), 4)
            settled_while_held = stops.exists()
            kept_draft = draft_visible()
            server.release.set()
            assert wait(term, lambda: stops.exists() and bool(stops.read_text().strip()))
            return (displayed, kept_draft, settled_while_held,
                    json.loads(stops.read_text().splitlines()[0]), server.requests)
        finally:
            server.release.set()
            term.close()
            server.shutdown()
            thread.join()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    exe = str(parser.parse_args().binary.resolve(strict=True))
    failures = []
    for mode in ("regular", "fullscreen"):
        for key, expected in [("Esc", (True, True, True, "aborted", 1)),
                              ("Ctrl+C", (True, False, False, "stop", 1))]:
            observed = check(exe, key, mode)
            print(f"{mode} {key}: {observed}", flush=True)
            if observed != expected:
                failures.append(f"{mode} {key}: observed {observed}, expected {expected}")
    if failures:
        raise SystemExit("\n".join(failures))
