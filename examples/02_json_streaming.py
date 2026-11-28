#!/usr/bin/env python3
"""Example 02: Consuming `--mode json` newline-delimited streaming events."""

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


def main(binary: str | None = None) -> None:
    typo = find_typo_binary(binary)

    def respond(index: int, _body: dict) -> list[dict]:
        if index == 0:
            return tool_call_chunks("call_bash", "bash", {"command": "echo STREAM_OK"})
        return text_chunks("Command output confirmed: STREAM_OK.", chunk_size=8)

    with tempfile.TemporaryDirectory() as tmp, MockProviderServer(respond) as server:
        root = Path(tmp)
        agent_dir = root / "agent"
        work_dir = root / "work"
        work_dir.mkdir()
        write_local_models(agent_dir, server.port)

        result = subprocess.run(
            [
                str(typo),
                "--mode",
                "json",
                "--no-session",
                "--no-extensions",
                "--provider",
                "local",
                "--model",
                "mock-1",
                "Run echo STREAM_OK",
            ],
            cwd=work_dir,
            env=base_env(agent_dir, root),
            capture_output=True,
            text=True,
            timeout=20,
            check=False,
        )
        assert result.returncode == 0, result.stderr

        events = [json.loads(line) for line in result.stdout.splitlines() if line.strip()]
        types = [e["type"] for e in events]
        for expected in (
            "agent_start",
            "turn_start",
            "tool_execution_start",
            "tool_execution_end",
            "message_update",
            "agent_end",
        ):
            assert expected in types, f"missing {expected} in {types}"

        deltas = "".join(
            e.get("assistantMessageEvent", {}).get("delta", "")
            for e in events
            if e["type"] == "message_update"
            and e.get("assistantMessageEvent", {}).get("type") == "text_delta"
        )
        assert deltas == "Command output confirmed: STREAM_OK.", repr(deltas)

    print(f"02_json_streaming: OK ({len(events)} JSONL events streamed)")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else None)
