#!/usr/bin/env python3
"""RPC commands sent while ctx.navigateTree is waiting for a branch summary.

    rpc_during_summary.py PI RUST

An extension command starts a summarising navigation and the provider holds the
reply for a few seconds. `get_state` is sent during that wait, then `abort`.
Records when each response arrived and whether the summary was still saved.
Needs branch-summaries.py (on main).
"""
import importlib.util
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading
import time

HERE = Path(__file__).resolve().parent
SOURCE = Path(os.environ.get("BRANCH_SUMMARIES",
              HERE.parents[2] / "tests/reference/branch-summaries.py"))
spec = importlib.util.spec_from_file_location("summaries", SOURCE)
b = importlib.util.module_from_spec(spec)
spec.loader.exec_module(b)

normal = b.completions
HOLD = 8


def held(reply, body):
    time.sleep(HOLD)
    yield from normal("text", body)


b.completions = held


def run(binary, command, root, provider):
    source = b.extension_source().replace('pi.on("session_before_tree", () => (', 'void (() => (')
    box = b.Box(root, binary, provider, extension=source)
    proc = subprocess.Popen([*box.command, "--mode", "rpc"], cwd=box.project, env=box.env,
                            stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                            stderr=subprocess.DEVNULL, text=True)
    lines = queue.Queue()

    def read():
        for line in proc.stdout:
            lines.put((time.monotonic(), json.loads(line)))

    threading.Thread(target=read, daemon=True).start()

    def send(value):
        proc.stdin.write(json.dumps(value) + "\n")
        proc.stdin.flush()

    try:
        send({"id": "jump", "type": "prompt", "message": "/jump u1"})
        end = time.monotonic() + 15
        while not provider.requests:
            assert time.monotonic() < end, "no summary request"
            time.sleep(0.05)
        sent = time.monotonic()
        send({"id": "during", "type": command})
        arrived, response, notes = None, None, []
        end = sent + HOLD + 8
        while time.monotonic() < end:
            try:
                at, value = lines.get(timeout=0.2)
            except queue.Empty:
                continue
            if value.get("type") == "response" and value.get("id") == "during":
                arrived, response = round(at - sent, 1), value
            if value.get("method") == "notify":
                notes.append(value.get("message"))
        return {"answered_after_s": arrived,
                "answered_during_summary": arrived is not None and arrived < HOLD - 2,
                "success": response and response.get("success"),
                "summaries_saved": len(box.summaries()), "notes": notes}
    finally:
        proc.kill()
        proc.wait()


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    provider = b.Provider()
    failed = 0
    with tempfile.TemporaryDirectory() as directory:
        for command in ("get_state", "abort"):
            outcomes = {}
            for name, binary in zip(("pi", "rust"), sys.argv[1:]):
                try:
                    outcomes[name] = run(Path(binary).resolve(strict=True), command,
                                         Path(directory).resolve() / f"{command}-{name}", provider)
                except AssertionError as error:
                    outcomes[name] = {"error": str(error)}
            keys = ("answered_during_summary", "success", "summaries_saved")
            same = all(k in outcomes["pi"] and outcomes["pi"][k] == outcomes["rust"].get(k) for k in keys)
            failed += not same
            print("MATCH" if same else "DIFFER", command)
            print(json.dumps(outcomes, indent=1))
    return int(failed > 0)


if __name__ == "__main__":
    sys.exit(main())
