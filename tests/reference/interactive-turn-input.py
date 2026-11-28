"""Exercise Pi's active editor, queue and cancellation with a loopback provider."""
from contextlib import contextmanager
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
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        content = request["messages"][-1]["content"]
        self.server.last_prompt = content if isinstance(content, str) else "".join(
            block.get("text", "") for block in content
        )
        self.server.requests += 1
        self.server.prompts.append(self.server.last_prompt)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        try:
            self.chunk("BEGIN_STREAM", None)
            self.server.started.set()
            if self.server.flood:
                for index in range(2000):
                    if self.server.release.wait(0.003):
                        break
                    self.chunk(f"line {index}\n", None)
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


@contextmanager
def held_turn(exe, mode, flood=False, extension_code=None):
    with tempfile.TemporaryDirectory(prefix="pi-active-input-") as directory, \
            ThreadingHTTPServer(("127.0.0.1", 0), HeldResponse) as server:
        root = Path(directory)
        server.started, server.release = threading.Event(), threading.Event()
        server.requests = 0
        server.prompts = []
        server.flood = flood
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
        extensions = ["-e", str(extension)]
        if extension_code is not None:
            extra = root / "edit-at-settlement.mjs"
            extra.write_text(extension_code)
            extensions.extend(["-e", str(extra)])
        term = Pty(exe, ["--offline", "--no-session", "--provider", "fixture", "--model",
                         "local", *extensions, "--tui-mode", mode],
                   base_env(root, {"PI_TEST_STOPS": str(stops)}), directory)
        try:
            def editor_ready():
                rows = term.screen.snapshot()
                return any("─" * 20 in row["text"] for row in rows) and any(
                    "local" in row["text"] and "%" in row["text"] for row in rows
                )

            assert wait(term, editor_ready, 20), "editor never opened"
            os.write(term.master, b"initial")
            assert wait(term, lambda: any("initial" in r["text"] for r in term.screen.snapshot()))
            os.write(term.master, b"\r")
            assert wait(term, server.started.is_set, 15), "provider never received initial turn"
            yield term, server, stops
        finally:
            server.release.set()
            term.close()
            server.shutdown()
            thread.join()


def check(exe, key, mode):
    with held_turn(exe, mode) as (term, server, stops):
        os.write(term.master, b"VISIBLE_DRAFT")

        def draft_visible():
            return any("VISIBLE_DRAFT" in "".join(cell.text for cell in row)
                       for row in term.screen.grid)

        displayed = wait(term, draft_visible, 2)
        # Insert before the final T after the turn settles to verify the saved cursor.
        os.write(term.master, b"\x1b[D")
        end = time.monotonic() + 0.25
        while time.monotonic() < end:
            term.read_some(0.05)
        os.write(term.master, b"\x1b" if key == "Esc" else b"\x03")
        if key == "Esc":
            wait(term, stops.exists, 4)
        else:
            wait(term, lambda: not draft_visible(), 4)
        settled_while_held = stops.exists()
        kept_draft = draft_visible()
        server.release.set()
        assert wait(term, lambda: stops.exists() and bool(stops.read_text().strip()))
        outcome = (displayed, kept_draft, settled_while_held,
                   json.loads(stops.read_text().splitlines()[0]), server.requests)
        end = time.monotonic() + 0.25
        while time.monotonic() < end:
            term.read_some(0.05)
        os.write(term.master, b"X\r")
        assert wait(term, lambda: server.requests == 2), "next prompt did not reach provider"
        return (*outcome, server.last_prompt)


def check_queue(exe, mode, restore):
    with held_turn(exe, mode) as (term, server, stops):
        def visible(fragment):
            return any(fragment in row["text"] for row in term.screen.snapshot())

        os.write(term.master, b"STEER_MESSAGE\r")
        assert wait(term, lambda: visible("Steering: STEER_MESSAGE")), "missing steering row"
        os.write(term.master, b"NEXT_MESSAGE\x1b[13;3u")
        assert wait(term, lambda: visible("Follow-up: NEXT_MESSAGE")), "missing follow-up row"
        assert server.prompts == ["initial"]
        if restore:
            os.write(term.master, b"UNSENT")
            assert wait(term, lambda: visible("UNSENT"))
            os.write(term.master, b"\x1b[1;3A")
            assert wait(term, lambda: visible("STEER_MESSAGE") and not visible("Steering:"))
            assert wait(term, lambda: visible("Restored 2 queued messages to editor")), "missing two-message status"
            os.write(term.master, b"!")
            assert wait(term, lambda: visible("UNSENT!")), "dequeue lost the edit position"
            os.write(term.master, b"\x1b")
            assert wait(term, stops.exists), "Esc failed to abort after restoring the queue"
            server.release.set()
            os.write(term.master, b"\r")
            assert wait(term, lambda: server.requests == 2)
        else:
            server.release.set()
            assert wait(term, lambda: server.requests == 3), server.prompts
        return server.prompts


def check_dequeue_status(exe, mode):
    with held_turn(exe, mode) as (term, server, stops):
        def shows(text):
            return any(text in row["text"] for row in term.screen.snapshot())

        dequeue = b"\x1b[1;3A"
        os.write(term.master, dequeue)
        assert wait(term, lambda: shows("No queued messages to restore")), "missing empty-queue status"
        os.write(term.master, b"QUEUED_ONCE\r")
        assert wait(term, lambda: shows("Steering: QUEUED_ONCE"))
        os.write(term.master, dequeue)
        assert wait(term, lambda: shows("Restored 1 queued message to editor")), "missing single-message status"
        assert server.prompts == ["initial"]
        server.release.set()
        assert wait(term, stops.exists)
        # Wait for a fresh status write after the idle editor takes over.
        offset = len(term.raw)
        os.write(term.master, dequeue)
        assert wait(term, lambda: b"No queued messages to restore" in term.raw[offset:] and shows("No queued messages to restore")), "missing idle dequeue status"


def check_streaming_cancel(exe, mode):
    with held_turn(exe, mode, flood=True) as (term, server, stops):
        assert wait(term, lambda: b"line 10" in term.raw), "no streaming output"
        os.write(term.master, b"pause")
        assert wait(term, lambda: any("pause" in r["text"] for r in term.screen.snapshot()))
        os.write(term.master, b"\x1b")
        assert wait(term, lambda: stops.is_file() and '"aborted"' in stops.read_text(), 4)
        assert server.prompts == ["initial"]


def check_debug(exe, mode):
    with held_turn(exe, mode) as (term, server, stops):
        os.write(term.master, b"/debug\r")
        os.write(term.master, b"\x1b")
        assert wait(term, stops.exists), "Esc stopped responding after /debug"
        server.release.set()
        assert wait(term, lambda: (stops.parent / "pi-debug.log").is_file()), "/debug produced no log"
        assert server.prompts == ["initial"], server.prompts


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    exe = str(parser.parse_args().binary.resolve(strict=True))
    failures = []
    for mode in ("regular", "fullscreen"):
        for key, expected in [("Esc", (True, True, True, "aborted", 1, "VISIBLE_DRAFXT")),
                              ("Ctrl+C", (True, False, False, "stop", 1, "X"))]:
            observed = check(exe, key, mode)
            print(f"{mode} {key}: {observed}", flush=True)
            if observed != expected:
                failures.append(f"{mode} {key}: observed {observed}, expected {expected}")
        for restore, expected in [
            (False, ["initial", "STEER_MESSAGE", "NEXT_MESSAGE"]),
            (True, ["initial", "STEER_MESSAGE\n\nNEXT_MESSAGE\n\nUNSENT!"]),
        ]:
            observed = check_queue(exe, mode, restore)
            print(f"{mode} {'dequeue' if restore else 'delivery'}: {observed}", flush=True)
            if observed != expected:
                failures.append(f"{mode} queue: observed {observed}, expected {expected}")
        check_dequeue_status(exe, mode)
        print(f"{mode} dequeue status while busy and idle", flush=True)
        check_streaming_cancel(exe, mode)
        print(f"{mode} Esc during continuous output", flush=True)
        check_debug(exe, mode)
        print(f"{mode} /debug stayed local", flush=True)
    if failures:
        raise SystemExit("\n".join(failures))
