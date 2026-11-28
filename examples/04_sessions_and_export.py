#!/usr/bin/env python3
"""Example 04: Persistent sessions (`--session-id`, `-c`, `--fork`) and HTML `--export`."""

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
        if index == 0:
            return text_chunks("Remembering token ALPHA_99.")
        history_text = json.dumps(body["messages"])
        assert "ALPHA_99" in history_text, f"missing prior session context: {history_text}"
        if index == 1:
            return text_chunks("Continued session recalls ALPHA_99.")
        return text_chunks("Forked branch also recalls ALPHA_99.")

    with tempfile.TemporaryDirectory() as tmp, MockProviderServer(respond) as server:
        root = Path(tmp)
        agent_dir = root / "agent"
        session_dir = root / "sessions"
        work_dir = root / "work"
        work_dir.mkdir()
        write_local_models(agent_dir, server.port)
        env = base_env(agent_dir, root)
        env["TYPO_SESSION_DIR"] = str(session_dir)

        common = [
            str(typo),
            "-p",
            "--no-extensions",
            "--provider",
            "local",
            "--model",
            "mock-1",
        ]

        # 1. Start a named session
        r1 = subprocess.run(
            [*common, "--session-id", "demo-main", "Store ALPHA_99"],
            cwd=work_dir, env=env, capture_output=True, text=True, timeout=20,
        )
        assert r1.returncode == 0 and "ALPHA_99" in r1.stdout, r1.stderr

        # 2. Continue it with `-c`
        r2 = subprocess.run(
            [*common, "-c", "What token did we store?"],
            cwd=work_dir, env=env, capture_output=True, text=True, timeout=20,
        )
        assert r2.returncode == 0 and "Continued session" in r2.stdout, r2.stderr

        # 3. Fork into a separate branch
        r3 = subprocess.run(
            [*common, "--fork", "demo-main", "--session-id", "demo-fork", "Confirm on fork"],
            cwd=work_dir, env=env, capture_output=True, text=True, timeout=20,
        )
        assert r3.returncode == 0 and "Forked branch" in r3.stdout, r3.stderr

        # 4. Export the main session transcript to a self-contained HTML viewer
        session_files = sorted(session_dir.rglob("*demo-main*.jsonl"))
        assert session_files, f"no session JSONL found under {session_dir}"
        html_out = root / "transcript.html"
        r4 = subprocess.run(
            [str(typo), "--export", str(session_files[0]), str(html_out)],
            cwd=work_dir, env=env, capture_output=True, text=True, timeout=20,
        )
        assert r4.returncode == 0 and html_out.is_file(), r4.stderr
        html = html_out.read_text()
        assert "<html" in html.lower() and "typo" in html.lower()

    print("04_sessions_and_export: OK (create, continue, fork, HTML export)")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else None)
