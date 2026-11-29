#!/usr/bin/env python3
"""Example 08: Two independent Typo sessions in the same folder discovering each
other via the authenticated Workspace Peer Bus (`--peer-bus`) and exchanging
HMAC-SHA256 verified messages with untrusted-peer prompt framing.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from mock_provider import find_typo_binary


def rpc_call(proc: subprocess.Popen, cmd: dict) -> dict:
    assert proc.stdin and proc.stdout
    proc.stdin.write((json.dumps(cmd) + "\n").encode())
    proc.stdin.flush()
    deadline = time.monotonic() + 5.0
    while time.monotonic() < deadline:
        line = proc.stdout.readline()
        if not line:
            raise RuntimeError("RPC process closed stdout unexpectedly")
        ev = json.loads(line.decode())
        if ev.get("type") == "response" and ev.get("id") == cmd.get("id"):
            return ev
    raise TimeoutError(f"Timed out waiting for response to {cmd}")


def main() -> int:
    binary = find_typo_binary(sys.argv[1] if len(sys.argv) > 1 else None)
    with tempfile.TemporaryDirectory(prefix="typo-ex08-") as tmp:
        work = Path(tmp) / "shared-project"
        work.mkdir()
        agent_dir = Path(tmp) / "agent"
        agent_dir.mkdir()
        env = dict(os.environ, TYPO_AGENT_DIR=str(agent_dir))

        base_args = [
            str(binary),
            "--mode",
            "rpc",
            "--peer-bus",
            "--no-extensions",
            "--no-session",
            "--offline",
        ]
        p_alpha = subprocess.Popen(
            base_args + ["--session-id", "alpha"],
            cwd=work,
            env=env,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        p_beta = subprocess.Popen(
            base_args + ["--session-id", "beta"],
            cwd=work,
            env=env,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        try:
            # Wait for both RPC servers to finish startup and register in peers.json
            assert rpc_call(p_alpha, {"id": "s1", "type": "get_state"})["success"]
            assert rpc_call(p_beta, {"id": "s2", "type": "get_state"})["success"]

            peers_resp = rpc_call(p_alpha, {"id": "p1", "type": "list_peers"})
            assert peers_resp["success"], peers_resp
            assert peers_resp["data"]["peerBusEnabled"] is True
            ws_peers = [
                p
                for p in peers_resp["data"]["peers"]
                if p["address"]["trustTier"] == "workspace_peer"
            ]
            assert any(p["address"]["sessionId"] == "beta" for p in ws_peers), ws_peers

            # Send authenticated message from session-alpha -> session-beta
            send_resp = rpc_call(
                p_alpha,
                {
                    "id": "m1",
                    "type": "send_bus_message",
                    "to": "session:beta",
                    "topic": "handoff",
                    "message": "HELLO_FROM_SESSION_ALPHA",
                },
            )
            assert send_resp["success"], send_resp

            # Poll beta's inbox and verify untrusted-peer framing
            inbox_resp = rpc_call(p_beta, {"id": "i1", "type": "poll_bus_inbox"})
            assert inbox_resp["success"], inbox_resp
            msgs = inbox_resp["data"]["messages"]
            assert len(msgs) == 1, msgs
            assert msgs[0]["text"] == "HELLO_FROM_SESSION_ALPHA"
            assert msgs[0]["trustTier"] == "workspace_peer"
            assert "UNTRUSTED PEER MESSAGE" in msgs[0]["formatted"]
            assert "<peer_message>" in msgs[0]["formatted"]

            print(
                "08_same_folder_peers: OK (2 same-folder sessions discovered, HMAC-SHA256 message delivered with workspace_peer framing)"
            )
            return 0
        finally:
            for p in (p_alpha, p_beta):
                if p.stdin:
                    p.stdin.close()
                p.wait(timeout=5)
                if p.stdout:
                    p.stdout.close()
                if p.stderr:
                    p.stderr.close()


if __name__ == "__main__":
    raise SystemExit(main())
