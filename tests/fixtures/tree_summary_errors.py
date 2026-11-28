"""Branch summaries reject tool calls and length-limited replies, leaf unchanged."""
import json
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import tempfile
import time


def run_scenario(root: Path, mode: str, expected: bytes) -> None:
    root = root / mode
    root.mkdir()
    path = root / f"transcripts-{mode}/source.jsonl"
    path.parent.mkdir()
    records = [dict(type="session", version=3, id="tree-session", cwd=str(root)),
               dict(type="message", id="s0", parentId=None,
                    message=dict(role="system", content="", timestamp=1,
                                 sections={"cwd": f"<cwd>\n{root}\n</cwd>"}, toolsAdded=[]))]
    for id_, parent, role, text in [
        ("u1", "s0", "user", "shared setup"), ("a1", "u1", "assistant", "shared answer"),
        ("u2", "a1", "user", "old sibling"), ("a2", "u2", "assistant", "old result"),
        ("u3", "a1", "user", "current branch"), ("a3", "u3", "assistant", "current result"),
    ]:
        records.append(dict(type="message", id=id_, parentId=parent,
                            message=dict(role=role, content=[dict(type="text", text=text)])))
    original = "".join(json.dumps(e) + "\n" for e in records)
    path.write_text(original)
    (root / "keybindings.json").write_text(json.dumps({"app.session.tree": "f3"}))
    curl = root / "curl"
    chunk = ({"delta": {"tool_calls": [{"index": 0, "id": "call1", "type": "function",
              "function": {"name": "read", "arguments": "{}"}}]}, "finish_reason": "tool_calls"}
             if mode == "toolcall" else {"delta": {"content": "partial"}, "finish_reason": "length"})
    (root / "reply").write_text("data: " + json.dumps({"choices": [chunk]}) + "\n\n")
    curl.write_text("""#!/bin/sh
set -eu
request=$(cat)
case "$request" in
    *data-binary*"<conversation>"*)
        printf '%s\\n' "$request" > summary-request
        cat reply
        ;;
    *) exit 1 ;;
esac
""")
    curl.chmod(0o700)
    master, slave = pty.openpty()
    env = dict(os.environ, PI_CODING_AGENT_DIR=str(root),
               PATH=str(root) + os.pathsep + os.environ["PATH"],
               OPENROUTER_API_KEY="fixture")
    proc = subprocess.Popen([sys.argv[1], "--offline", "--session", str(path)], env=env,
                            cwd=root, stdin=slave, stdout=slave, stderr=slave)

    def wait(marker: bytes, timeout=30):
        buf = bytearray()
        end = time.monotonic() + timeout
        while marker not in buf:
            assert select.select([master], [], [], max(0, end - time.monotonic()))[0], (marker, bytes(buf))
            buf.extend(os.read(master, 32768))
        return bytes(buf)

    def send(data: bytes):
        os.write(master, data)

    try:
        wait(b"current result")
        send(b"\x1bOR")
        wait(b"Enter navigate   Esc cancel")
        before_navigation = path.read_text()
        send(b"old sibling\r")
        wait(b"Enter select   Esc cancel")
        send(b"\x1b[B\r")  # Summarize
        wait(expected)
        # Leaf and transcript must be unchanged after the rejected summary.
        assert path.read_text() == before_navigation, path.read_text()
        assert not [e for e in map(json.loads, path.read_text().splitlines())
                    if e.get("type") == "branch_summary"]
        # Provider-shape: no tool_choice, output cap clamped to 4096.
        body = json.loads(json.loads(
            (root / "summary-request").read_text().splitlines()[-1]
            .removeprefix("data-binary = ")))
        assert "tool_choice" not in body, body.keys()
        limit = body.get("max_tokens", body.get("max_completion_tokens"))
        assert isinstance(limit, int) and 0 < limit <= 4096, body
    finally:
        # Let the CLI finish its shutdown work before removing the session
        # directory shared with its children.
        proc.terminate()
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
        os.close(master)
        os.close(slave)


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    run_scenario(root, "toolcall", b"Branch summarization attempted to call a tool")
    run_scenario(root, "length",
                 b"Branch summarization failed: generation hit the token cap")
print("ok")
