#!/usr/bin/env python3
"""Example 05: Custom provider + `--append-system-prompt` + stdio MCP server tool call."""

from __future__ import annotations

import json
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

MCP_SERVER = Path(__file__).resolve().parent / "mcp_echo_server.py"


def main(binary: str | None = None) -> None:
    typo = find_typo_binary(binary)

    def respond(index: int, body: dict) -> list[dict]:
        system_msgs = [m for m in body["messages"] if m["role"] == "system"]
        assert any("TYPO_CUSTOM_RULE" in str(m.get("content")) for m in system_msgs), system_msgs
        tool_names = [t["function"]["name"] for t in body.get("tools", [])]
        mcp_tool = next((n for n in tool_names if n.endswith("echo_upper")), None)
        assert mcp_tool is not None, f"MCP tool not declared in {tool_names}"

        if index == 0:
            return tool_call_chunks("call_mcp", mcp_tool, {"text": "hello mcp"})
        tool_reply = [m for m in body["messages"] if m["role"] == "tool"][-1]["content"]
        assert "ECHO: HELLO MCP" in str(tool_reply), tool_reply
        return text_chunks("MCP server replied: ECHO: HELLO MCP")

    with tempfile.TemporaryDirectory() as tmp, MockProviderServer(respond) as server:
        root = Path(tmp)
        agent_dir = root / "agent"
        work_dir = root / "work"
        work_dir.mkdir()
        write_local_models(agent_dir, server.port)
        env = base_env(agent_dir, root)

        # Register the local stdio MCP server via Typo's CLI
        add = subprocess.run(
            [
                str(typo),
                "mcp",
                "add",
                "echo",
                "--exposure",
                "direct",
                "--",
                sys.executable,
                str(MCP_SERVER),
            ],
            cwd=work_dir, env=env, capture_output=True, text=True, timeout=15,
        )
        assert add.returncode == 0, add.stderr

        # Verify `typo mcp list --json` discovers the tool
        listed = subprocess.run(
            [str(typo), "mcp", "list", "--json"],
            cwd=work_dir, env=env, capture_output=True, text=True, timeout=15,
        )
        assert listed.returncode == 0, listed.stderr
        assert "echo_upper" in listed.stdout, listed.stdout

        # Invoke the MCP tool through an agent turn
        run = subprocess.run(
            [
                str(typo),
                "-p",
                "--no-session",
                "--provider",
                "local",
                "--model",
                "mock-1",
                "--append-system-prompt",
                "TYPO_CUSTOM_RULE: Always confirm MCP output verbatim.",
                "Call echo_upper with 'hello mcp'.",
            ],
            cwd=work_dir, env=env, capture_output=True, text=True, timeout=20,
        )
        assert run.returncode == 0, run.stderr
        assert "ECHO: HELLO MCP" in run.stdout, run.stdout

    print("05_custom_provider_and_mcp: OK (mcp add, mcp list --json, tool call)")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else None)
