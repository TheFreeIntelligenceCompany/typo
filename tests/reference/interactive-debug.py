"""Exercise /debug and its keyboard shortcut against either Pi binary, offline."""
import argparse
import json
import os
import re
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from pty_cells import Pty, base_env


def until(term, predicate, label):
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline:
        term.read_some(0.05)
        if predicate():
            return
    raise AssertionError(f"{label}: {bytes(term.raw[-500:])!r}")


def snapshot(log):
    text = log.read_text()
    header, history = text.split("\n=== Agent messages (JSONL) ===\n")
    assert re.match(r"Debug output at \d{4}-\d\d-\d\dT.*Z\nTerminal: 80x24\n", header)
    meta, listing = header.split("\n\n=== All rendered lines with visible widths ===\n")
    rows = []
    for i, line in enumerate(listing.splitlines()):
        match = re.fullmatch(r"\[(\d+)\] \(w=(\d+)\) (.*)", line)
        assert match and int(match[1]) == i
        rows.append((int(match[2]), json.loads(match[3])))
    assert rows and meta.endswith(f"Total lines: {len(rows)}")
    assert any("─" * 80 in row and width == 80 for width, row in rows)
    return rows, [json.loads(line) for line in history.splitlines() if line]


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.requests.append(body)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for delta, finish in [({"role": "assistant", "content": "fixture reply"}, None), ({}, "stop")]:
            data = {"model": "local", "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}
            self.wfile.write(f"data: {json.dumps(data)}\n\n".encode())
        self.wfile.write(b"data: [DONE]\n\n")


def run(exe, mode, server, check_error):
    with tempfile.TemporaryDirectory(prefix="pi-debug-test-") as directory:
        root = Path(directory)
        port = server.server_address[1]
        config = {"baseUrl": f"http://127.0.0.1:{port}/v1", "api": "openai-completions",
                  "apiKey": "fixture", "models": [{"id": "local", "name": "Local fixture"}]}
        (root / "models.json").write_text(json.dumps({"providers": {"fixture": config}}))
        log = root / "pi-debug.log"
        log.write_text("stale log")
        log.chmod(0o644)
        server.requests.clear()
        term = Pty(exe, ["--offline", "--no-session", "--tui-mode", mode, "--provider",
                         "fixture", "--model", "local"], base_env(root), directory)
        try:
            until(term, lambda: ("─" * 20).encode() in term.raw, "editor ready")

            def trigger(keys):
                # Full screen repaints an earlier confirmation, so the file must be new as well.
                log.write_text("stale log")
                offset = len(term.raw)
                os.write(term.master, keys)
                last = ""

                def written():
                    # Whole once it has its last section and has stopped growing.
                    nonlocal last
                    before, last = last, log.read_text()
                    return (b"Debug log written" in term.raw[offset:]
                            and "\n=== Agent messages (JSONL) ===\n" in last and last == before)
                until(term, written, "debug confirmation")
                return snapshot(log)

            _, history = trigger(b"/debug\r")
            assert not server.requests and not history
            # The log holds the whole conversation, so only its owner may read it.
            if check_error:
                assert log.stat().st_mode & 0o777 == 0o600, oct(log.stat().st_mode)
            for keys in [b"\x1b[100;6u", b"\x1b[27;6;100~"]:
                prefix = b"preserved draft" if keys.endswith(b"u") else b""
                rows, history = trigger(prefix + keys)
                assert any("preserved draft" in row for _, row in rows)
                assert not server.requests and not history
            os.write(term.master, b"\r")
            until(term, lambda: b"fixture reply" in term.raw, "submitted draft")
            _, history = trigger(b"/debug\r")
            user = next(m for m in history if m["role"] == "user")
            assert "preserved draft" in json.dumps(user["content"])
            assert any(m["role"] == "assistant" and "fixture reply" in json.dumps(m) for m in history)
            assert len(server.requests) == 1
            assert b"preserved draft" in json.dumps(server.requests[0]["messages"][-1]).encode()
            if check_error:
                log.unlink()
                log.mkdir()
                offset = len(term.raw)
                os.write(term.master, b"/debug\r")
                until(term, lambda: b"Could not write debug log" in term.raw[offset:], "write error")
                log.rmdir()
                trigger(b"/debug\r")
                assert log.stat().st_mode & 0o777 == 0o600, oct(log.stat().st_mode)
                assert len(server.requests) == 1
            print(f"{Path(exe).name} {mode} passed", flush=True)
        finally:
            term.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--check-write-error", action="store_true")
    args = parser.parse_args()
    with ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server:
        server.requests = []
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            for mode in ("regular", "fullscreen"):
                run(str(args.binary.resolve()), mode, server, args.check_write_error)
        finally:
            server.shutdown()
            thread.join()
