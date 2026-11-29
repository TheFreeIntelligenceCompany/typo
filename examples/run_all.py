#!/usr/bin/env python3
"""Run all Typo offline examples end-to-end and verify pass/fail."""

from __future__ import annotations

import subprocess
import sys
import time
from pathlib import Path

from mock_provider import find_typo_binary

EXAMPLES_DIR = Path(__file__).resolve().parent
SCRIPTS = [
    "01_print_and_tools.py",
    "02_json_streaming.py",
    "03_rpc_client.py",
    "04_sessions_and_export.py",
    "05_custom_provider_and_mcp.py",
    "06_js_extension_tool.py",
    "07_subagents_streaming.mjs",
    "08_same_folder_peers.py",
]


def main() -> int:
    binary = find_typo_binary(sys.argv[1] if len(sys.argv) > 1 else None)
    print(f"Running {len(SCRIPTS)} Typo examples against {binary}...\n")
    failures = 0
    total_start = time.monotonic()
    for name in SCRIPTS:
        script = EXAMPLES_DIR / name
        runner = ["node", str(script), str(binary)] if name.endswith(".mjs") else [sys.executable, str(script), str(binary)]
        start = time.monotonic()
        res = subprocess.run(
            runner,
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )
        elapsed = time.monotonic() - start
        if res.returncode == 0:
            summary = res.stdout.strip() or name
            print(f"  PASS  {elapsed:5.2f}s  {summary}")
        else:
            failures += 1
            print(f"  FAIL  {elapsed:5.2f}s  {name}")
            if res.stdout.strip():
                print("    stdout:", res.stdout.strip())
            if res.stderr.strip():
                print("    stderr:", res.stderr.strip())
    total_elapsed = time.monotonic() - total_start
    print(f"\nSummary: {len(SCRIPTS) - failures}/{len(SCRIPTS)} passed in {total_elapsed:.2f}s")
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())
