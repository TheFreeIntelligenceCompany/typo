"""A reopened conversation lists tool calls in the order they were made, each with its result."""
import fcntl
import json
import os
import pathlib
import pty
import re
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

with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp).resolve()
    agent, work = root / "agent", root / "work"
    agent.mkdir()
    work.mkdir()
    calls = [
        ("w1", "write", {"path": "first.txt", "content": "x"}, "Successfully wrote FIRSTRESULT"),
        ("b1", "bash", {"command": "echo SECONDCALL"}, "SECONDCALL"),
        ("w2", "write", {"path": "third.txt", "content": "y"}, "Successfully wrote THIRDRESULT"),
    ]
    content = [dict(type="toolCall", id=i, name=n, arguments=a) for i, n, a, _ in calls]
    entries = [
        dict(type="session", version=3, id="order", cwd=str(work), timestamp="2026-01-01T00:00:00Z"),
        dict(type="message", id="u", parentId=None, timestamp="2026-01-01T00:00:01Z", message=dict(role="user", content="do three things")),
        dict(type="message", id="a", parentId="u", timestamp="2026-01-01T00:00:02Z", message=dict(role="assistant", content=content, stopReason="toolUse")),
    ]
    parent = "a"
    for i, name, _, said in calls:
        entries.append(dict(type="message", id="r" + i, parentId=parent, timestamp="2026-01-01T00:00:03Z", message=dict(
            role="toolResult", toolCallId=i, toolName=name, isError=False,
            content=[dict(type="text", text=said)])))
        parent = "r" + i
    session = root / "order.jsonl"
    session.write_text("".join(json.dumps(e) + "\n" for e in entries))
    (agent / "settings.json").write_text(json.dumps({"theme": "dark"}))
    env = dict(_inherited(), PI_CODING_AGENT_DIR=str(agent), TERM="xterm-256color")
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 100, 0, 0))
    proc = subprocess.Popen([sys.argv[1], "--offline", "--session", str(session)], env=env, cwd=work,
                            stdin=slave, stdout=slave, stderr=slave)
    seen = bytearray()

    def screen():
        return re.sub(r"\x1b\][^\x07\x1b]*(\x07|\x1b\\)|\x1b\[[0-9;?<>=]*[ -/]*[@-~]", "", seen.decode("utf-8", "replace"))

    try:
        deadline = time.monotonic() + 20
        while "THIRDRESULT" not in screen():
            assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], screen()
            seen.extend(os.read(master, 32768))
        text = screen()
        order = [text.index(mark) for mark in ("first.txt", "FIRSTRESULT", "SECONDCALL", "third.txt", "THIRDRESULT")]
        assert order == sorted(order), (order, text)
    finally:
        proc.kill()
        proc.wait()
