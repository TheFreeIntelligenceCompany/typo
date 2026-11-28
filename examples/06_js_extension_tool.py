#!/usr/bin/env python3
"""Example 06: Loading a JS extension (`-e`) with a custom tool and `tool_call` guard."""

from __future__ import annotations

import shutil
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

EXTENSION = Path(__file__).resolve().parent / "extensions" / "word_count.mjs"


def main(binary: str | None = None) -> None:
    if shutil.which("node") is None:
        print("06_js_extension_tool: SKIPPED (node not found on PATH)")
        return

    typo = find_typo_binary(binary)

    def respond(index: int, body: dict) -> list[dict]:
        if index == 0:
            return tool_call_chunks(
                "call_wc", "word_count", {"text": "Typo is fast in Rust"}
            )
        if index == 1:
            last_tool = [m for m in body["messages"] if m["role"] == "tool"][-1]["content"]
            assert "words=5 chars=20" in str(last_tool), last_tool
            # Now try a blocked bash command to verify the `tool_call` guard hook
            return tool_call_chunks("call_blocked", "bash", {"command": "rm -rf /tmp/never"})
        last_tool = [m for m in body["messages"] if m["role"] == "tool"][-1]["content"]
        assert "Blocked destructive rm -rf" in str(last_tool), last_tool
        return text_chunks("word_count returned words=5 chars=20, and rm -rf was blocked.")

    with tempfile.TemporaryDirectory() as tmp, MockProviderServer(respond) as server:
        root = Path(tmp)
        agent_dir = root / "agent"
        work_dir = root / "work"
        work_dir.mkdir()
        write_local_models(agent_dir, server.port)

        result = subprocess.run(
            [
                str(typo),
                "-p",
                "--no-session",
                "--no-extensions",
                "-e",
                str(EXTENSION),
                "--provider",
                "local",
                "--model",
                "mock-1",
                "Count words and test the bash guard.",
            ],
            cwd=work_dir,
            env=base_env(agent_dir, root),
            capture_output=True,
            text=True,
            timeout=25,
            check=False,
        )
        assert result.returncode == 0, result.stderr
        assert "words=5 chars=20" in result.stdout and "blocked" in result.stdout, result.stdout

    print("06_js_extension_tool: OK (custom tool + tool_call block guard verified)")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else None)
