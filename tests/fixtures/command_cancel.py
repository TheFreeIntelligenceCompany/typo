"""Escape and Ctrl+C cancel a command that runs outside a model turn, in both terminal modes."""
from pty_helpers import drain_wait

import fcntl
import json
import os
from pathlib import Path
import pty
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time


# The developer's own credentials and settings must not reach this fixture.
# `TYPO_AGENT_DIR` outranks the `PI_CODING_AGENT_DIR` set below (`resources::agent_dir`) and
# `TYPO_OFFLINE` is honoured beside `PI_OFFLINE` (`resources::offline`), so both are dropped
# rather than pinned. Names are matched by shape, not listed: thirty key-shaped variables
# exist today. Tracked in #140.
def _inherited():
    return {k: v for k, v in os.environ.items()
            if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                "_CREDENTIALS", "_BASE_URL"))
                    or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                     "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                    or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))}

sys.path.append(str(Path(__file__).resolve().parent.parent / "reference"))
from pty_cells import Screen

for mode in ("regular", "fullscreen"):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        (root / "settings.json").write_text(json.dumps({"defaultProvider":"fixture","defaultModel":"a",
            "compaction":{"keepRecentTokens":1}}))
        (root / "models.json").write_text(json.dumps({"providers":{"fixture":{"apiKey":"test",
            "baseUrl":"https://example.invalid","models":[{"id":"a"}]}}}))
        session = root / "transcripts" / "test.jsonl"  # loose files in the agent dir get moved
        session.parent.mkdir()
        rows = [{"type":"session","version":3,"id":"cancel-test","timestamp":"2025-01-01T00:00:00.000Z","cwd":folder}]
        parent = None
        for number in range(4):
            for role in ("user", "assistant"):
                message = {"role":role,"content":[{"type":"text","text":f"{role} {number} " * 40}],"timestamp":number + 1}
                if role == "assistant":
                    message.update(api="openai-completions", provider="fixture", model="a", stopReason="stop",
                        usage={"input":1,"output":1,"cacheRead":0,"cacheWrite":0,"totalTokens":2,
                               "cost":{"input":0,"output":0,"cacheRead":0,"cacheWrite":0,"total":0}})
                rows.append({"type":"message","id":f"{role}{number}","parentId":parent,
                             "timestamp":"2025-01-01T00:00:00.000Z","message":message})
                parent = f"{role}{number}"
        session.write_text("".join(json.dumps(row) + "\n" for row in rows))
        extension = root / "slow.cjs"
        # The first hooks wait far longer than the test allows; only cancelling ends them.
        extension.write_text("""const fs=require("node:fs");
module.exports = pi => pi.on("session_before_compact", async (event, ctx) => {
    fs.appendFileSync("hooks", "x");
    if (fs.existsSync("ask")) {
        fs.writeFileSync("answer", String(await ctx.ui.confirm("Compact?", "Answer while compacting")));
    } else {
        await new Promise(resolve => {
            const timer = setTimeout(resolve, 60000);
            event.signal.addEventListener("abort", () => { clearTimeout(timer); resolve(); });
        });
    }
    return {cancel: true};
});
""")
        master, slave = pty.openpty()
        proc = subprocess.Popen([sys.argv[1], "--session", str(session), "--tui-mode", mode, "-e", extension],
                                cwd=root, env=dict(_inherited(), HOME=folder, PI_CODING_AGENT_DIR=folder, PI_OFFLINE="1"),
                                stdin=slave, stdout=slave, stderr=slave)
        os.close(slave)
        pending = bytearray()
        screen = Screen(80, 24)
        fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))

        def pump(until):
            if select.select([master], [], [], max(0, min(0.05, until - time.monotonic())))[0]:
                data = os.read(master, 32768)
                screen.feed(data)
                pending.extend(data)

        def expect(marker, timeout=30):
            limit = time.monotonic() + timeout
            while marker not in pending:
                assert time.monotonic() < limit, (mode, marker, bytes(pending[-1500:]))
                pump(limit)
            del pending[:pending.index(marker) + len(marker)]

        def hooks(count):
            limit = time.monotonic() + 30
            while not (root / "hooks").exists() or len((root / "hooks").read_text()) < count:
                assert time.monotonic() < limit, (mode, count, bytes(pending[-1500:]))
                pump(limit)

        def settle(seconds):
            limit = time.monotonic() + seconds
            while time.monotonic() < limit:
                pump(limit)

        try:
            expect(b"\x1b[7m \x1b[0m", 60)
            os.write(master, b"/compact\r")
            hooks(1)
            expect("Compacting context".encode(), 10)
            settle(0.3)
            if mode == "fullscreen":  # the command has left the message box
                shown = [row["text"] for row in screen.snapshot()]
                box = next(i for i, row in enumerate(shown) if row.startswith("─────"))
                assert not any("/compact" in row for row in shown[box:]), shown
            os.write(master, b"typed-meanwhile")
            settle(0.3)
            pending.clear()
            os.write(master, b"\x1b")
            expect(b"Compaction cancelled", 10)
            # What was typed while the command ran is now the draft.
            expect(b"typed-meanwhile", 10)
            os.write(master, b"\x7f" * len("typed-meanwhile"))
            settle(0.5)

            os.write(master, b"/compact\r")
            hooks(2)  # the cancellation above must not poison this run
            settle(0.3)
            pending.clear()
            os.write(master, b"\x03")
            expect(b"Compaction cancelled", 10)
            settle(0.5)

            # A dialog opened by the running command still gets the keys.
            (root / "ask").touch()
            os.write(master, b"/compact\r")
            expect(b"Answer while compacting", 30)
            # Enter right after typing was meant for the message box, so it answers nothing.
            settle(0.6)
            os.write(master, b"\r")
            settle(0.6)
            assert not (root / "answer").exists(), mode
            os.write(master, b"\x1b[B")
            settle(0.3)
            os.write(master, b"\r")
            expect(b"Compaction cancelled", 10)
            assert (root / "answer").read_text() == "true", mode

            os.write(master, b"/quit\r")
            assert drain_wait(proc, 10, master) == 0, mode
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
            os.close(master)
