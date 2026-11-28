#!/usr/bin/env python3
"""Example 03: Driving `typo --mode rpc` as a persistent duplex JSONL worker."""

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
    write_local_models,
)


def main(binary: str | None = None) -> None:
    typo = find_typo_binary(binary)

    def respond(index: int, body: dict) -> list[dict]:
        messages_dump = json.dumps(body["messages"])
        if "context summarization assistant" in messages_dump:
            return text_chunks("Summary: user asked two questions and received answers.")
        if index == 0:
            return text_chunks("First RPC reply.")
        return text_chunks("Second RPC reply with prior context.")

    with tempfile.TemporaryDirectory() as tmp, MockProviderServer(respond) as server:
        root = Path(tmp)
        agent_dir = root / "agent"
        work_dir = root / "work"
        work_dir.mkdir()
        write_local_models(agent_dir, server.port)
        (agent_dir / "settings.json").write_text(
            json.dumps({"compaction": {"keepRecentTokens": 1}}) + "\n"
        )

        proc = subprocess.Popen(
            [
                str(typo),
                "--mode",
                "rpc",
                "--no-extensions",
                "--provider",
                "local",
                "--model",
                "mock-1",
            ],
            cwd=work_dir,
            env=base_env(agent_dir, root),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        assert proc.stdin and proc.stdout and proc.stderr

        def send(cmd: dict) -> None:
            proc.stdin.write(json.dumps(cmd) + "\n")
            proc.stdin.flush()

        def read_until(predicate) -> dict:
            for line in proc.stdout:
                frame = json.loads(line)
                if predicate(frame):
                    return frame
            raise RuntimeError(f"RPC stream ended early: {proc.stderr.read()}")

        try:
            # 1. Inspect initial state
            send({"id": "st1", "type": "get_state"})
            state = read_until(lambda f: f.get("type") == "response" and f.get("id") == "st1")
            assert state["success"] and state["data"]["model"]["id"] == "mock-1", state

            # 2. First turn
            send({"id": "p1", "type": "prompt", "message": "Hello from turn 1"})
            read_until(lambda f: f.get("type") == "agent_settled")

            # 3. Second turn in the same persistent process
            send({"id": "p2", "type": "prompt", "message": "Follow up in turn 2"})
            read_until(lambda f: f.get("type") == "agent_settled")

            # 4. Inspect conversation messages
            send({"id": "gm1", "type": "get_messages"})
            msgs = read_until(lambda f: f.get("type") == "response" and f.get("id") == "gm1")
            chat_msgs = [
                m for m in msgs["data"]["messages"] if m.get("role") in ("user", "assistant")
            ]
            assert msgs["success"] and len(chat_msgs) == 4, msgs

            # 5. Trigger manual compaction over RPC
            send({"id": "cmp1", "type": "compact", "customInstructions": "Be concise"})
            cmp_res = read_until(lambda f: f.get("type") == "response" and f.get("id") == "cmp1")
            assert cmp_res["success"], cmp_res
        finally:
            proc.stdin.close()
            rc = proc.wait(timeout=10)
            stderr = proc.stderr.read()
        assert rc == 0, f"rpc exited {rc}: {stderr}"

    print("03_rpc_client: OK (get_state, 2 turns, get_messages, compact)")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else None)
