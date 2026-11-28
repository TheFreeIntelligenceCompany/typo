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

QUERY = b"\x1b[>7u\x1b[?u\x1b[c"
KITTY_ENABLE = b"\x1b[?7u"
KITTY_SHIFT_ENTER = b"\x1b[13;2u"
MODIFY_ENABLE = b"\x1b[>4;2m"
MODIFY_DISABLE = b"\x1b[>4;0m"
KITTY_DISABLE = b"\x1b[<u"
MODIFY_SHIFT_ENTER = b"\x1b[27;2;13~"
PROMPT = b"\x1b[7m \x1b[0m"


def termios_state(fd):
    state = termios.tcgetattr(fd)
    state[3] &= ~getattr(termios, "PENDIN", 0)
    return state


def run_case(binary, mode):
    with tempfile.TemporaryDirectory() as temp:
        root = pathlib.Path(temp)
        curl = root / "curl"
        curl.write_text(
            "#!/bin/sh\n"
            "cat > request\n"
            "printf 'data: {\"choices\":[{\"delta\":{\"content\":\"fixture answer\"},"
            "\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":1,"
            "\"completion_tokens\":1}}\\n\\n'\n"
        )
        curl.chmod(0o700)
        (root / "models.json").write_text(
            json.dumps(
                {
                    "providers": {
                        "fixture": {
                            "api": "openai-completions",
                            "apiKey": "dummy",
                            "baseUrl": "https://fixture.invalid",
                            "models": [{"id": "production"}],
                        }
                    }
                }
            )
        )
        (root / "settings.json").write_text(
            json.dumps({"defaultProvider": "fixture", "defaultModel": "production"})
        )
        env = dict(
            PATH=temp + os.pathsep + os.environ["PATH"],
            HOME=temp,
            PI_CODING_AGENT_DIR=temp,
            OPENROUTER_API_KEY="fixture",
            PI_OFFLINE="1",
            NO_COLOR="1",
            FORCE_COLOR="0",
        )
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
        original = termios_state(slave)
        proc = subprocess.Popen(
            [binary, "--no-session", "--tui-mode", "regular"],
            env=env,
            cwd=temp,
            stdin=slave,
            stdout=slave,
            stderr=slave,
        )
        output = bytearray()

        def read_until(marker, timeout=20.0):
            deadline = time.time() + timeout
            while marker not in output:
                remaining = deadline - time.time()
                assert remaining > 0, (marker, bytes(output).decode("utf-8", "replace"))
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
            initial = read_until(PROMPT)
            assert initial.count(QUERY) == 1, bytes(output[-2000:])
            if mode == "kitty":
                # Deliver the reply in two reads so it exercises the
                # negotiation fragment buffer rather than a single sequence.
                os.write(master, b"\x1b[?7")
                time.sleep(0.05)
                os.write(master, b"u")
                time.sleep(0.3)
                reply = KITTY_ENABLE
                shift_enter = KITTY_SHIFT_ENTER
                assert MODIFY_ENABLE not in output
            else:
                # A Device Attributes answer means this terminal did not
                # understand the Kitty query, so upstream enables xterm
                # modifyOtherKeys.
                os.write(master, b"\x1b[?1;2c")
                read_until(MODIFY_ENABLE)
                reply = b"\x1b[?1;2c"
                shift_enter = MODIFY_SHIFT_ENTER
            os.write(master, b"a" + shift_enter + b"b\r")
            read_until(b"fixture answer")
            line = (root / "request").read_text().splitlines()[-1]
            payload = json.loads(json.loads(line.removeprefix("data-binary = ")))
            observed = payload["messages"][-1]["content"][0]["text"]
            assert observed == "a\nb", {
                "mode": mode,
                "expected": "a\\nb",
                "observed": observed,
                "output_tail": bytes(output[-2000:]).decode("utf-8", "replace"),
            }
            for fragment in (b"[?7", b"u", b"[13;2u", b"[27;2;13~"):
                assert fragment.decode("ascii") not in observed, (fragment, observed)

            os.write(master, b"\x04")  # Ctrl+D exits the empty editor
            assert proc.wait(timeout=10) == 0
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


def main(binary):
    results = {
        "query": QUERY.decode("ascii"),
        "cases": {
            "kitty": run_case(binary, "kitty"),
            "modify_other_keys": run_case(binary, "modify"),
        },
    }
    results["ok"] = True
    path = os.environ.get("PI_KITTY_NEGOTIATION_RESULTS")
    if path:
        pathlib.Path(path).write_text(json.dumps(results, indent=2))
    print(json.dumps(results, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1]))
