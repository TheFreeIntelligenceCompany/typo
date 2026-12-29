"""Exercise credential entry, model selection, rotation and logout on a real PTY."""
from pty_helpers import drain_wait

import json
import os
from pathlib import Path
import pty
import select
import stat
import subprocess
import sys
import tempfile
import time

with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    env = {"SSH_CONNECTION": "test", "HOME": folder, "PI_CODING_AGENT_DIR": folder, "PATH": folder + ":/usr/bin:/bin", "TERM": "xterm", "FIXTURE_API_KEY":"unbound-fixture-key"}
    (root / "models.json").write_text(json.dumps({"providers":{"fixture":{"name":"Fixture Cloud","baseUrl":"http://fixture.invalid","models":[{"id":"test"}]}}}))
    curl = root / "curl"
    curl.write_text("""#!/bin/sh
while IFS= read -r arg; do
    case "$arg" in
        *"Bearer alpha-fixture-key"*) echo alpha >> calls ;;
        *"Bearer rotated-fixture-key"*) echo rotated >> calls ;;
        *"Bearer custom-fixture-key"*) echo custom >> calls ;;
    esac
done
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"fixture completed"},"finish_reason":"stop"}]}'
""")
    curl.chmod(0o700)
    master, slave = pty.openpty()
    proc = subprocess.Popen([sys.argv[1], "--no-session", "--tui-mode", "regular"], cwd=root, env=env, stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)
    pending, output = bytearray(), bytearray()

    def expect(marker):
        limit = time.monotonic() + 30
        while marker not in pending:
            assert select.select([master], [], [], max(0, limit - time.monotonic()))[0], (marker, bytes(pending[-350:]))
            chunk = os.read(master, 16384)
            pending.extend(chunk)
            output.extend(chunk)
        del pending[:pending.index(marker) + len(marker)]

    def send(line):
        os.write(master, line.encode() + b"\r")

    try:
        expect(b"\x1b[7m \x1b[0m")
        send("/logout")
        expect(b"No keys or sign-ins to remove")
        expect(b"\x1b[7m \x1b[0m")
        send("/login")
        expect(b"Connect a provider")
        send("openrouter")
        expect(b"Use an API key")
        send("\x1b[B")
        expect(b"API key \xc2\xb7 OpenRouter")
        send("alpha-fixture-key")
        expect(b"Saved API key for OpenRouter. Selected")
        expect(b"\x1b[7m \x1b[0m")
        auth = root / "auth.json"
        assert json.loads(auth.read_text()) == {"openrouter":{"type":"api_key","key":"alpha-fixture-key","unchecked":True}}
        assert stat.S_IMODE(auth.stat().st_mode) == 0o600
        auth.chmod(0o660)
        assert json.loads((root / "settings.json").read_text())["defaultModel"] == "moonshotai/kimi-k2.6"
        send("first call")
        expect(b"fixture completed")
        expect(b"\x1b[7m \x1b[0m")
        send("/login OPENROUTER\x01")
        expect(b"Use an API key")
        send("\x1b[B")
        expect(b"API key \xc2\xb7 OpenRouter")
        send("rotated-fixture-key")
        expect(b"Replaced the API key for OpenRouter.")
        # A write makes it owner-only again, whatever mode it had: a decided difference from Pi.
        assert stat.S_IMODE(auth.stat().st_mode) == 0o600
        expect(b"\x1b[7m \x1b[0m")
        send("second call")
        expect(b"fixture completed")
        expect(b"\x1b[7m \x1b[0m")
        send("/login Fixture Cloud\x01")
        expect(b"Typo checks the key")
        os.write(master,b"\x1b")
        expect(b"\x1b[7m \x1b[0m")
        assert list(json.loads(auth.read_text())) == ["openrouter"]
        send("/login fixture\x01")
        expect(b"Typo checks the key")
        send("custom-fixture-key")
        expect(b"Saved API key for Fixture Cloud")
        expect(b"\x1b[7m \x1b[0m")
        send("/model fixture/test\x01")
        expect(b"Model: test")
        expect(b"\x1b[7m \x1b[0m")
        send("third call")
        expect(b"fixture completed")
        expect(b"\x1b[7m \x1b[0m")
        send("/logout")
        expect(b"Remove a key or sign-in")
        send("fixture")
        expect(b"Remove the Fixture Cloud key?")
        # A leftover Enter removes nothing, and the question says why.
        send("")
        expect(b"This question just opened.")
        assert "fixture" in json.loads(auth.read_text())
        time.sleep(0.55)  # An Enter in the first half second is not an answer.
        send("")
        expect(b"Removed the Fixture Cloud key. Choose another model with /model.")
        expect(b"\x1b[7m \x1b[0m")
        # Nothing is sent without a model: the message stays in the box.
        send("fourth call")
        expect(b"Your message is still in the box. Choose a model with Ctrl+L")
        os.write(master, b"\x03")
        time.sleep(0.3)
        send("/login Amazon Bedrock\x01")
        expect(b"Connect Amazon Bedrock")
        send("\x1b[B")
        expect(b"Enter AWS profile name")
        send("fixture-profile")
        expect(b"Saved API key for Amazon Bedrock")
        expect(b"\x1b[7m \x1b[0m")
        assert json.loads(auth.read_text())["amazon-bedrock"] == {"type":"api_key", "env":{"AWS_PROFILE":"fixture-profile"}}
        send("/logout")
        expect(b"Remove a key or sign-in")
        send("bedrock")
        expect(b"Remove the Amazon Bedrock key?")
        time.sleep(0.55)  # An Enter in the first half second is not an answer.
        send("")
        expect(b"Removed the Amazon Bedrock key.")
        expect(b"\x1b[7m \x1b[0m")
        send("/quit")
        assert drain_wait(proc, 10, master) == 0
        assert json.loads(auth.read_text()) == {"openrouter":{"type":"api_key","key":"rotated-fixture-key"}}
        # Each key is used for its own check and its own request, never a later one.
        calls = (root / "calls").read_text().splitlines()
        assert list(dict.fromkeys(calls)) == ["alpha", "rotated", "custom"] and calls == sorted(calls, key=["alpha", "rotated", "custom"].index), calls
        assert all(key not in output for key in (b"alpha-fixture-key", b"rotated-fixture-key", b"custom-fixture-key"))
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
    # A fresh process discovers the surviving stored credential.
    def query(kind):
        result = subprocess.run([sys.argv[1], "--mode", "rpc", "--no-session"], cwd=root, env=env,
            input=json.dumps({"type":kind})+"\n", capture_output=True, text=True, check=True, timeout=30)
        return next(f["data"] for f in map(json.loads,result.stdout.splitlines()) if f.get("command") == kind)
    assert query("get_state")["model"]["provider"] == "openrouter"
    assert not any(m["provider"] == "fixture" for m in query("get_available_models")["models"])
    models = json.loads((root / "models.json").read_text())
    models["providers"]["fixture"]["apiKey"] = "${FIXTURE_API_KEY}"
    (root / "models.json").write_text(json.dumps(models))
    assert any(m["provider"] == "fixture" and m["id"] == "test" for m in query("get_available_models")["models"])
