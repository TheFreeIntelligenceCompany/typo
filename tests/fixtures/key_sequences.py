"""Legacy rxvt/SCO key sequences must be consumed as keys, not typed text.

Feeds `\\x1b[[5~`, `\\x1b[[6~`, `\\x1b[a`, `\\x1b[2$` and `\\x1b[2^` inside a
draft between printable characters.  The provider request must contain exactly
`abcdefgh`, which fails when stdin reassembly or `decode_escape_sequence` stops
at the second bracket (or at the `$` intermediate byte) and leaves
`5~`/`6~`/`a`/`2$`/`2^` behind as text.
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

with tempfile.TemporaryDirectory() as tmp:
    root = pathlib.Path(tmp)
    curl = root / "curl"
    curl.write_text(
        "#!/bin/sh\n"
        "cat > request\n"
        "printf 'data: {\"choices\":[{\"delta\":{\"content\":\"fixture answer\"},"
        "\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":1,"
        "\"completion_tokens\":1}}\\n\\n'\n"
    )
    curl.chmod(0o700)
    env = dict(
        PATH=tmp + os.pathsep + os.environ["PATH"],
        HOME=tmp,
        PI_CODING_AGENT_DIR=tmp,
        OPENROUTER_API_KEY="fixture",
        PI_OFFLINE="1",
        NO_COLOR="1",
        FORCE_COLOR="0",
    )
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
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
    proc = subprocess.Popen(
        [sys.argv[1], "--no-session", "--tui-mode", "regular"],
        env=env,
        cwd=tmp,
        stdin=slave,
        stdout=slave,
        stderr=slave,
    )
    output = bytearray()

    def until(marker, timeout=20):
        deadline = time.time() + timeout
        while marker not in output:
            remaining = deadline - time.time()
            assert remaining > 0, bytes(output)
            if select.select([master], [], [], remaining)[0]:
                output.extend(os.read(master, 16384))
        return bytes(output)

    try:
        until(b"\x1b[7m \x1b[0m")
        time.sleep(0.2)
        os.write(master, b"ab\x1b[[5~cd\x1b[[6~ef\x1b[a\x1b[2$\x1b[2^gh\r")
        # The reply can render while the turn still owns the keyboard. The
        # idle footer includes the first completed request's output token.
        until("↓1 ".encode())
        assert b"fixture answer" in output
        line = (root / "request").read_text().splitlines()[-1]
        payload = json.loads(json.loads(line.removeprefix("data-binary = ")))
        observed = payload["messages"][-1]["content"][0]["text"]
        assert observed == "abcdefgh", {
            "expected": "abcdefgh",
            "observed": observed,
            "output_tail": bytes(output[-2000:]).decode("utf-8", "replace"),
        }
        # No fragment of the sequences may have been typed into the draft.
        for fragment in ("5~", "6~", "[a", "[2$", "[2^"):
            assert fragment not in observed, (fragment, observed)
        assert proc.poll() is None
        os.write(master, b"\x04")  # Ctrl+D exits the empty editor
        assert proc.wait(timeout=10) == 0
    finally:
        proc.kill()
        proc.wait()
        os.close(slave)
        os.close(master)
