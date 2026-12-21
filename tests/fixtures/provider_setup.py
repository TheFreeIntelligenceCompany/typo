"""Exercise ChatGPT's real authorization prompt without completing sign-in."""
from pty_helpers import drain_wait

import fcntl
import json
import os
from pathlib import Path
import pty
import re
import select
import struct
import subprocess
import sys
import termios
import tempfile
import time
from urllib.parse import parse_qs, urlsplit


with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    path = root / "empty-bin"
    path.mkdir()
    (root / "settings.json").write_text(
        json.dumps({"freeModeAtStartup": False, "autoUpdate": "off", "sound": "off"})
    )
    env = {
        "HOME": folder,
        "PI_CODING_AGENT_DIR": folder,
        "TYPO_AGENT_DIR": folder,
        "TMPDIR": folder,
        "PATH": str(path),
        "TERM": "xterm",
        "PI_SKIP_VERSION_CHECK": "1",
        "SSH_CONNECTION": "fixture-terminal",
    }
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
    proc = subprocess.Popen(
        [
            sys.argv[1],
            "--no-session",
            "--no-context-files",
            "--no-extensions",
            "--tui-mode",
            "regular",
        ],
        cwd=root,
        env=env,
        stdin=slave,
        stdout=slave,
        stderr=slave,
    )
    os.close(slave)
    output = bytearray()

    def expect(marker, start=0):
        deadline = time.monotonic() + 30
        while marker not in output[start:]:
            remaining = deadline - time.monotonic()
            assert remaining > 0 and select.select([master], [], [], remaining)[0], (
                "terminal did not reach the expected sign-in state"
            )
            output.extend(os.read(master, 16384))
        return bytes(output[start:])

    def send(line):
        os.write(master, line.encode() + b"\r")

    try:
        expect(b"\x1b[7m \x1b[0m")
        send("/login chatgpt")
        prompt = expect(b"Tab copies the full URL")
        match = re.search(
            rb"https://auth\.openai\.com/api/accounts/authorize[^\r\n]+", prompt
        )
        assert match is not None, "authorization URL was missing or truncated"
        auth_url = match.group().decode("ascii")
        parsed = urlsplit(auth_url)
        query = parse_qs(parsed.query)
        assert parsed.scheme == "https" and parsed.netloc == "auth.openai.com"
        assert parsed.path == "/api/accounts/authorize"
        assert query.get("response_type") == ["code"]
        assert query.get("code_challenge_method") == ["S256"]
        assert len(query.get("state", [""])[0]) >= 32
        assert len(query.get("code_challenge", [""])[0]) >= 32
        assert query.get("nonce") and query.get("client_id")
        redirect = urlsplit(query.get("redirect_uri", [""])[0])
        assert redirect.scheme == "http"
        assert redirect.hostname == "127.0.0.1"
        assert redirect.port is not None and 1 <= redirect.port <= 65535
        assert redirect.path == "/auth/callback"

        before = len(output)
        send("")
        expect(b"Waiting for sign-in.", before)
        assert proc.poll() is None, "blank callback input closed the sign-in prompt"

        before = len(output)
        pasted = redirect._replace(query="code=bad&state=wrong").geturl()
        os.write(master, b"\x1b[200~" + pasted.encode() + b"\x1b[201~")
        expect(b"Input hidden. Enter to validate.", before)
        before = len(output)
        os.write(master, b"\r")
        expect(b"Wrong login. Use the latest link.", before)
        assert b"state=wrong" not in output, "callback input leaked into terminal output"
        before = len(output)
        send("not-a-callback")
        expect(b"Paste the full callback URL.", before)
        assert proc.poll() is None, "invalid callback input closed the sign-in prompt"

        os.write(master, b"\x1b")
        expect(b"\x1b[7m \x1b[0m", len(output))
        auth = root / "auth.json"
        assert not auth.exists() or json.loads(auth.read_text()) == {}
        send("/quit")
        assert drain_wait(proc, 10, master) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
