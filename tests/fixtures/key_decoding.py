"""Real-terminal evidence for Kitty keyboard protocol negotiation.

The pinned TUI writes ``ESC[>7u ESC[?u ESC[c`` after entering raw mode, treats a
``ESC[?<flags>u`` reply as a successful Kitty handshake, and falls back to
xterm ``modifyOtherKeys`` when the terminal answers the Device Attributes query
instead.  It disables both features again on exit.

This fixture drives the production terminal reader in a PTY and checks:

* the exact startup query is emitted;
* a fragmented Kitty reply (split inside the 150 ms reassembly window) is
  consumed rather than typed into the draft;
* after the handshake the native Shift+Enter sequence creates a newline;
* a Device Attributes reply enables modifyOtherKeys, and the corresponding
  Shift+Enter encoding also creates a newline;
* the shutdown sequences disable Kitty/modifyOtherKeys;
* the slave terminal's termios state is restored.

Results are written as JSON when ``PI_KITTY_NEGOTIATION_RESULTS`` is set.
"""

import fcntl
import json
import os
import pathlib
import pty
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from threading import Thread

QUERY = b"\x1b[>7u\x1b[?u\x1b[c"
KITTY_REPLY = b"\x1b[?7u"
KITTY_SHIFT_ENTER = b"\x1b[13;2u"
MODIFY_ENABLE = b"\x1b[>4;2m"
MODIFY_DISABLE = b"\x1b[>4;0m"
KITTY_DISABLE = b"\x1b[<u"
SEQUENCES = (
    (b"\x1b[27;2;69~", "E"),       # shift+e
    (b"\x1b[27;2;196~", "\u00c4"),  # shift+ä
    (b"\x1b[27;2;32~", " "),        # shift+space
    (b"\x1b[27;2;13~", "\n"),       # shift+enter
)
IGNORED = b"\x1b[27;6;69~"         # ctrl+shift+e is not printable


def termios_state(fd):
    state = termios.tcgetattr(fd)
    state[3] &= ~getattr(termios, "PENDIN", 0)
    return state


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        content = body["messages"][-1]["content"]
        if isinstance(content, list):
            content = "".join(part["text"] for part in content if part.get("type") == "text")
        self.server.prompts.append(content)
        event = {"choices": [{"index": 0, "delta": {"content": "fixture answer"},
                              "finish_reason": "stop"}]}
        data = f"data: {json.dumps(event)}\n\ndata: [DONE]\n\n".encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def run_case(binary, mode):
    with tempfile.TemporaryDirectory() as temp, ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server:
        root = pathlib.Path(temp)
        extension = root / "observe-keys.mjs"
        extension.write_text(
            'import { writeFileSync } from "node:fs";\n'
            'import { isKittyProtocolActive as current } from "@earendil-works/pi-tui";\n'
            'import { isKittyProtocolActive as legacy } from "@mariozechner/pi-tui";\n'
            'export default pi => pi.on("input", () => {\n'
            '  writeFileSync("protocol.json", JSON.stringify([current(), legacy()]));\n'
            '});\n'
        )
        server.prompts = []
        Thread(target=server.serve_forever, daemon=True).start()
        (root / "models.json").write_text(
            json.dumps(
                {
                    "providers": {
                        "fixture": {
                            "api": "openai-completions",
                            "apiKey": "dummy",
                            "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
                            "models": [{"id": "production"}],
                        }
                    }
                }
            )
        )
        (root / "settings.json").write_text(
            json.dumps({"defaultProvider": "fixture", "defaultModel": "production", "tuiMode": "regular"})
        )
        env = dict(
            PATH=os.environ["PATH"],
            HOME=temp,
            PI_CODING_AGENT_DIR=temp,
            PI_SKIP_VERSION_CHECK="1",
            PI_OFFLINE="1",
            NO_COLOR="1",
            FORCE_COLOR="0",
        )
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
        original = termios_state(slave)
        proc = subprocess.Popen(
            [binary, "--no-session", "--offline", "-e", str(extension)],
            env=env,
            cwd=temp,
            stdin=slave,
            stdout=slave,
            stderr=slave,
        )
        output = bytearray()

        def read_until(marker, timeout=20.0, retry_startup=False):
            deadline = time.monotonic() + timeout
            last_submit = time.monotonic()
            while marker not in output:
                remaining = deadline - time.monotonic()
                assert remaining > 0, (marker, bytes(output).decode("utf-8", "replace"))
                # Official Pi restores the submitted draft if startup is still running.
                if retry_startup and b"Startup is still in progress" in output and not server.prompts:
                    if time.monotonic() - last_submit >= 0.5:
                        os.write(master, b"\r")
                        last_submit = time.monotonic()
                    remaining = min(remaining, 0.5)
                if select.select([master], [], [], remaining)[0]:
                    output.extend(os.read(master, 16384))
            return bytes(output)

        def drain():
            while select.select([master], [], [], 0.1)[0]:
                chunk = os.read(master, 16384)
                if not chunk:
                    break
                output.extend(chunk)

        try:
            initial = read_until(QUERY)
            assert initial.count(QUERY) == 1, bytes(output[-2000:])
            if mode == "kitty":
                # Deliver the reply in two reads so it exercises the
                # negotiation fragment buffer rather than a single sequence.
                os.write(master, b"\x1b[?7")
                time.sleep(0.05)
                os.write(master, b"u")
                time.sleep(0.3)
                reply = KITTY_REPLY
                draft, expected = b"a" + KITTY_SHIFT_ENTER + b"b", "a\nb"
                assert MODIFY_ENABLE not in output
            else:
                # A Device Attributes answer means this terminal did not
                # understand the Kitty query, so upstream enables xterm
                # modifyOtherKeys.
                os.write(master, b"\x1b[?1;2c")
                read_until(MODIFY_ENABLE)
                reply = b"\x1b[?1;2c"
                draft = b"x" + b"".join(seq + b"y" for seq, _ in SEQUENCES) + IGNORED + b"z"
                expected = "x" + "".join(text + "y" for _, text in SEQUENCES) + "z"
            read_until(b"production")
            os.write(master, draft + b"\r")
            read_until(b"fixture answer", retry_startup=True)
            assert len(server.prompts) == 1, server.prompts
            active = json.loads((root / "protocol.json").read_text())
            assert active == [mode == "kitty"] * 2, (mode, active)
            observed = server.prompts[0]
            assert observed == expected, {
                "mode": mode,
                "expected": expected,
                "observed": observed,
                "output_tail": bytes(output[-2000:]).decode("utf-8", "replace"),
            }
            for fragment in (b"[?7", b"u", b"[13;2u", b"[27;2;13~"):
                assert fragment.decode("ascii") not in observed, (fragment, observed)

            os.write(master, b"/quit\r")
            deadline = time.monotonic() + 15
            while proc.poll() is None:
                assert time.monotonic() < deadline, bytes(output[-2000:])
                if select.select([master], [], [], 0.1)[0]:
                    output.extend(os.read(master, 16384))
            assert proc.returncode == 0
            drain()
            assert KITTY_DISABLE in output, bytes(output[-2000:])
            if mode == "modify":
                assert MODIFY_DISABLE in output, bytes(output[-2000:])
            restored = termios_state(slave)
            assert restored == original, {
                "before": original,
                "after": restored,
                "mode": mode,
            }
            return {
                "mode": mode,
                "query": QUERY.decode("ascii"),
                "query_count": initial.count(QUERY),
                "reply": reply.decode("ascii"),
                "reply_fragmented": mode == "kitty",
                "modify_other_keys_enabled": MODIFY_ENABLE in output,
                "observed_prompt": observed,
                "extension_kitty_active": active,
                "cleanup": {
                    "kitty_disable": KITTY_DISABLE.decode("ascii"),
                    "modify_other_keys_disable": MODIFY_DISABLE.decode("ascii")
                    if MODIFY_DISABLE in output
                    else None,
                },
                "termios_restored": True,
            }
        finally:
            proc.kill()
            proc.wait()
            os.close(slave)
            os.close(master)
            server.shutdown()


def main(binary, negotiate=False):
    modify = run_case(binary, "modify")
    decoding = {
        "observed": modify["observed_prompt"],
        "sequences": [{"sequence": seq.decode("ascii"), "text": text} for seq, text in SEQUENCES],
        "ignored": IGNORED.decode("ascii"),
        "fragments_absent": True,
    }
    if negotiate:
        results = {"ok": True, "query": QUERY.decode("ascii"), "decoding": decoding,
                   "cases": {"kitty": run_case(binary, "kitty"), "modify_other_keys": modify}}
        path = os.environ.get("PI_KITTY_NEGOTIATION_RESULTS")
    else:
        results = decoding
        path = os.environ.get("PI_KEY_DECODING_RESULTS")
    if path:
        pathlib.Path(path).write_text(json.dumps(results, indent=2))
    print(json.dumps(results, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1], "--negotiate" in sys.argv[2:]))
