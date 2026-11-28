#!/usr/bin/env python3
"""Earlier messages stay on screen while the interactive UI runs more turns.

    interactive-turn-history.py BINARY [BINARY ...]

Each binary runs in tmux against a loopback provider, in the default fullscreen
mode and in regular mode, with a fresh and a resumed session. Needs tmux.
"""
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        content = body["messages"][-1]["content"]
        if not isinstance(content, str):
            content = "".join(part.get("text", "") for part in content)
        if content == "refused":
            data = json.dumps({"error": {"message": "FIXTURE-REFUSED"}}).encode()
            self.send_response(400)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            return
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Connection", "close")
        self.end_headers()
        # Several delayed chunks keep the working line and live frame repainting.
        pieces = ["reply-", "to-", content, "\n"]
        if content == "slow":
            pieces += [f"\nstreamed-{n}\n" for n in range(24)]
        for piece in pieces:
            self.event({"content": piece}, None)
            time.sleep(0.25)
        self.event({}, "stop")
        self.wfile.write(b"data: [DONE]\n\n")

    def event(self, delta, reason):
        value = {"choices": [{"index": 0, "delta": delta, "finish_reason": reason}]}
        self.wfile.write(f"data: {json.dumps(value)}\n\n".encode())
        self.wfile.flush()


def session_file(root, project):
    def entry(id_, parent, role, text):
        message = {"role": role, "timestamp": 1, "content": [{"type": "text", "text": text}]}
        if role == "assistant":
            message.update(api="openai-completions", provider="fixture", model="local", stopReason="stop",
                           usage={"input": 1, "output": 1, "cacheRead": 0, "cacheWrite": 0, "totalTokens": 2,
                                  "cost": {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0, "total": 0}})
        return {"type": "message", "id": id_, "parentId": parent,
                "timestamp": "2026-01-01T00:00:00.000Z", "message": message}

    rows = [{"type": "session", "version": 3, "id": "history", "timestamp": "2026-01-01T00:00:00.000Z",
             "cwd": str(project)},
            entry("u", None, "user", "resumed-question"), entry("a", "u", "assistant", "resumed-answer")]
    path = root / "session.jsonl"
    path.write_text("".join(json.dumps(row) + "\n" for row in rows))
    return path


def run(binary, url, mode, resumed, scenario=None):
    with tempfile.TemporaryDirectory(prefix="pi-turn-history-") as directory:
        root = Path(directory).resolve()
        project, agent = root / "project", root / "agent"
        project.mkdir()
        agent.mkdir()
        (agent / "models.json").write_text(json.dumps({"providers": {"fixture": {
            "baseUrl": url, "api": "openai-completions", "apiKey": "fixture",
            "models": [{"id": "local"}]}}}))
        settings = {"defaultProvider": "fixture", "defaultModel": "local"}
        if mode == "regular":
            settings["tuiMode"] = "regular"
        (agent / "settings.json").write_text(json.dumps(settings))
        env = {"PATH": os.environ["PATH"], "HOME": str(root), "TERM": "xterm-256color",
               "PI_CODING_AGENT_DIR": str(agent), "PI_OFFLINE": "1", "LANG": "en_US.UTF-8"}
        args = [binary, "--offline"]
        args += ["--session", str(session_file(root, project))] if resumed else ["--no-session"]
        command = "env -i " + " ".join(shlex.quote(f"{k}={v}") for k, v in env.items())
        command += " " + shlex.join(args) + "; sleep 60"
        tmux = ["tmux", "-L", f"history-{os.getpid()}-{time.monotonic_ns()}", "-f", "/dev/null"]

        def screen():
            return subprocess.run([*tmux, "capture-pane", "-p", "-t", "p"],
                                  capture_output=True, text=True).stdout

        def wait(marker, timeout=20):
            end = time.monotonic() + timeout
            while time.monotonic() < end:
                if marker in screen():
                    time.sleep(0.8)
                    return
                time.sleep(0.1)
            raise AssertionError(f"no {marker!r}:\n{screen()}")

        def keys(*values):
            subprocess.run([*tmux, "send-keys", "-t", "p", *values], check=True)

        def expect(markers):
            lines = [line.strip() for line in screen().splitlines()]
            wrong = {m: lines.count(m) for m in markers if lines.count(m) != 1}
            assert not wrong, f"expected once, found {wrong}:\n" + "\n".join(l for l in lines if l)

        def expect_reload_notice():
            lines = [line.rstrip() for line in screen().splitlines()]
            notice = " Reloaded keybindings, extensions, skills, prompts, themes, and context files"
            assert lines.count(notice) == 1, f"expected one complete reload notice:\n{screen()}"

        subprocess.run([*tmux, "new-session", "-d", "-s", "p", "-x", "100", "-y", "20" if scenario in ("page-up", "page-up-streaming", "dequeue-page-up-streaming", "error") else "60",
                        "-c", str(project), command], check=True)
        try:
            wait("(auto)")
            shown = ["resumed-question", "resumed-answer"] if resumed else []
            expect(shown)
            def submit(word, marker=None):
                keys("-l", word)
                time.sleep(0.3)
                keys("Enter")
                wait(marker or f"reply-to-{word}")

            if scenario in ("page-up", "page-up-streaming", "dequeue-page-up-streaming"):
                # More turns than fit on screen, then page back to the first one.
                for word in ("first", "second", "third", "fourth", "fifth", "sixth"):
                    submit(word)
                if scenario in ("page-up-streaming", "dequeue-page-up-streaming"):
                    submit("slow", "streamed-3")
                if scenario == "dequeue-page-up-streaming":
                    keys("-l", "restore-while-streaming")
                    keys("Enter")
                    wait("Steering: restore-while-streaming")
                    keys("M-Up")
                    wait("Restored 1 queued message to editor")
                for _ in range(12):
                    keys("PageUp")
                    time.sleep(0.15)
                time.sleep(0.5)
                expect(["first"])
                if scenario in ("page-up-streaming", "dequeue-page-up-streaming"):
                    # The reply keeps arriving without moving the reader.
                    time.sleep(6)
                    expect(["first"])
                    for _ in range(14):
                        keys("PageDown")
                        time.sleep(0.15)
                    wait("streamed-23")
                    expect(["streamed-23"])
                return
            if scenario == "reload":
                # A reload rebuilds the chat from the session, so the messages
                # from before it and the reload notice both stay on screen.
                submit("first")
                expect(shown + ["first", "reply-to-first"])
                keys("-l", "/reload")
                time.sleep(0.5)
                keys("Escape")
                time.sleep(0.2)
                keys("Enter")
                wait("Reloaded")
                time.sleep(1)
                expect(shown + ["first", "reply-to-first"])
                expect_reload_notice()
                submit("second")
                expect(shown + ["first", "reply-to-first", "second", "reply-to-second"])
                expect_reload_notice()
                return
            if scenario == "session-info":
                submit("first")
                submit("/session", "Session Info")
                time.sleep(1)
                assert "Session Info" in screen(), "session info erased after redraw"
                return
            if scenario == "error":
                submit("first")
                submit("refused", "FIXTURE-REFUSED")
                time.sleep(1)
                text = screen()
                assert "FIXTURE-REFUSED" in text, "error left the screen:\n" + text
                expect(["first", "reply-to-first", "refused"])
                return
            for word in ("first", "second", "third"):
                keys("-l", word)
                time.sleep(0.3)
                keys("Enter")
                wait(f"reply-to-{word}")
                shown += [word, f"reply-to-{word}"]
                expect(shown)
        finally:
            subprocess.run([*tmux, "kill-server"], capture_output=True)


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    server = ThreadingHTTPServer(("127.0.0.1", 0), Provider)
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{server.server_address[1]}/v1"
    failed = 0
    for binary in sys.argv[1:]:
        binary = str(Path(binary).resolve(strict=True))
        plan = [(mode, resumed, None) for mode in ("fullscreen", "regular") for resumed in (False, True)]
        plan += [(mode, resumed, "reload") for mode in ("fullscreen", "regular") for resumed in (False, True)]
        plan += [("fullscreen", False, name) for name in ("page-up", "page-up-streaming", "dequeue-page-up-streaming", "error", "session-info")]
        for mode, resumed, scenario in plan:
            label = f"{binary} {mode} {'resumed' if resumed else 'fresh'}{' ' + scenario if scenario else ''}"
            try:
                run(binary, url, mode, resumed, scenario)
                print("pass", label, flush=True)
            except AssertionError as error:
                failed += 1
                print("FAIL", label, flush=True)
                print("    " + str(error).replace("\n", "\n    "), flush=True)
    return int(failed > 0)


if __name__ == "__main__":
    sys.exit(main())
