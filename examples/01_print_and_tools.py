#!/usr/bin/env python3
"""Example 01: Single-shot print mode (`-p`) with built-in `read` and `write` tools."""

from __future__ import annotations

import subprocess
import sys
import tempfile
from pathlib import Path

from mock_provider import (
    MockProviderServer,
    base_env,
    find_typo_binary,
    text_chunks,
    tool_call_chunks,
    write_local_models,
)


def main(binary: str | None = None) -> None:
    typo = find_typo_binary(binary)

    def respond(index: int, body: dict) -> list[dict]:
        if index == 0:
            return tool_call_chunks("call_read", "read", {"path": "input.txt"})
        if index == 1:
            tool_reply = [m for m in body["messages"] if m["role"] == "tool"][-1]["content"]
            content = tool_reply if isinstance(tool_reply, str) else "".join(
                b.get("text", "") for b in tool_reply if isinstance(b, dict)
            )
            assert "hello from typo" in content, f"unexpected read output: {content!r}"
            return tool_call_chunks(
                "call_write",
                "write",
                {"path": "output.txt", "content": content.upper()},
            )
        return text_chunks("Read input.txt and wrote uppercased text to output.txt.")

    with tempfile.TemporaryDirectory() as tmp, MockProviderServer(respond) as server:
        root = Path(tmp)
        agent_dir = root / "agent"
        work_dir = root / "work"
        work_dir.mkdir()
        (work_dir / "input.txt").write_text("hello from typo\n")
        write_local_models(agent_dir, server.port)

        result = subprocess.run(
            [
                str(typo),
                "-p",
                "--no-session",
                "--no-extensions",
                "--provider",
                "local",
                "--model",
                "mock-1",
                "Read input.txt and write an uppercase copy to output.txt.",
            ],
            cwd=work_dir,
            env=base_env(agent_dir, root),
            capture_output=True,
            text=True,
            timeout=20,
            check=False,
        )
        assert result.returncode == 0, result.stderr
        assert "wrote uppercased text" in result.stdout, result.stdout
        assert (work_dir / "output.txt").read_text() == "HELLO FROM TYPO\n"
        assert len(server.requests) == 3

    print("01_print_and_tools: OK (3 turns, read + write verified)")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else None)
