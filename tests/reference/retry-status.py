"""Compare retry success, exhaustion, backoff text and the final error line."""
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

CUSTOM_WORKING = """export default pi => {
  pi.on("session_start", (_, ctx) => {
    ctx.ui.setWorkingVisible(false);
    ctx.ui.setWorkingIndicator({ frames: ["[CUSTOM]"], intervalMs: 4000 });
    ctx.ui.setWorkingMessage("Custom working");
  });
};
"""


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.requests.append(body)
        succeed = self.server.scenario == "success" and len(self.server.requests) >= 3
        if succeed:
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


def screen(term):
    return ["".join(cell.text for cell in row).rstrip() for row in term.screen.grid]


def check(binary, mode, scenario):
    with tempfile.TemporaryDirectory(prefix="pi-retry-status-") as directory, \
            ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server:
        root = Path(directory)
        server.scenario = scenario
        server.requests = []
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        provider = {"baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
                    "api": "openai-completions", "apiKey": "fixture", "models": [{"id": "local"}]}
        (root / "models.json").write_text(json.dumps({"providers": {"fixture": provider}}))
        retry = {"baseDelayMs": 1000, "maxRetries": 2, "provider": {"maxRetries": 0}}
        (root / "settings.json").write_text(json.dumps({"retry": retry}))
        args = ["--offline", "--no-session", "--provider", "fixture", "--model", "local",
                "--tui-mode", mode]
        if scenario == "failure":
            # The retry indicator must stay visible and use its own loader even
            # when the normal working line is hidden and customised.
            (root / "working.mjs").write_text(CUSTOM_WORKING)
            args[2:2] = ["-e", str(root / "working.mjs")]
        term = Pty(binary, args, base_env(root), directory, width=115)
        seen = []
        try:
            end = time.monotonic() + 8
            while time.monotonic() < end:
                term.read_some(0.05)
                lines = screen(term)
                text = "\n".join(lines)
                if (any(re.search(r"─{20}", line) for line in lines)
                        and "Startup is still in progress" not in text):
                    break
            else:
                raise AssertionError(f"{mode} prompt did not appear: " + "\n".join(screen(term)))
            os.write(term.master, b"success-fixture\r" if scenario == "success" else b"initial\r")
            end = time.monotonic() + 20
            while time.monotonic() < end:
                term.read_some(0.05)
                lines = screen(term)
                seen.extend(lines)
                text = "\n".join(lines)
                if scenario == "failure" and re.search(
                        r"Error: Retry failed after 2 attempts: 503: "
                        r'\{"message":"Service unavailable"\}', text):
                    break
                if scenario == "success" and "TURN_OK" in text:
                    break
            else:
                raise AssertionError(f"{mode} {scenario} did not settle: " + "\n".join(screen(term)))
            history = "\n".join(seen)
            assert re.search(r"Retrying \(1/2\) in 1s\.\.\. \(esc(?:ape)? to cancel\)", history), \
                f"{mode} {scenario}: first retry countdown missing:\n{history}"
            assert re.search(r"Retrying \(2/2\) in 2s\.\.\. \(esc(?:ape)? to cancel\)", history), \
                f"{mode} {scenario}: second backoff missing:\n{history}"
            assert len(server.requests) == 3, \
                f"{mode} {scenario}: {len(server.requests)} provider requests, expected 3"
            if scenario == "failure":
                assert "[CUSTOM]" not in history and "Custom working" not in history, \
                    f"{mode}: retry used the hidden custom working line:\n{history}"
                text = "\n".join(screen(term))
                errors = [line for line in text.splitlines()
                          if line.strip().startswith("Error: 503:")]
                assert len(errors) == 3, f"{mode}: per-attempt errors {errors!r}"
                assert "Retry failed" in text
            else:
                assert "Retry failed" not in "\n".join(screen(term)), \
                    f"{mode}: a recovered retry reported failure"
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
        for scenario in ("failure", "success"):
            try:
                check(binary, mode, scenario)
                print(f"{mode} {scenario} retry status passed", flush=True)
            except AssertionError as error:
                failures.append(f"{mode} {scenario}: {error}")
    if failures:
        raise SystemExit("\n".join(failures))
