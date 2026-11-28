#!/usr/bin/env python3
"""Compare RPC replay of saved JavaScript strings and opaque extension keys."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile


def replay(binary, root):
    root.mkdir()
    stamp = "2026-01-01T00:00:00.000Z"
    # All three keys are distinct in a JavaScript object.
    broken = "A\uD83DB"
    entries = [
        dict(type="session", version=3, id="fixture", timestamp=stamp, cwd=str(root)),
        dict(type="message", id="u1", parentId=None, timestamp=stamp,
             message=dict(role="user", content=[dict(type="text", text=broken)], timestamp=0)),
        dict(type="custom", customType="opaque", id="c1", parentId="u1", timestamp=stamp,
             data={"AB": 1, broken: 2, r"A\ud83dB": 3}),
        dict(type="message", id="u2", parentId="c1", timestamp=stamp,
             message=dict(role="user", content="valid", timestamp=0)),
    ]
    session = root / "session.jsonl"
    session.write_text("".join(json.dumps(entry, ensure_ascii=True) + "\n" for entry in entries))
    response = subprocess.run(
        [binary, "--mode", "rpc", "--offline", "--no-extensions", "--session", session],
        cwd=root, text=True, input='{"type":"get_entries","id":"replay"}\n',
        env=dict(HOME=str(root), PATH=os.environ["PATH"], PI_CODING_AGENT_DIR=str(root / "agent"),
                 PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1"),
        capture_output=True, check=True, timeout=20,
    )
    replies = [row for line in response.stdout.splitlines()
               if (row := json.loads(line)).get("id") == "replay"]
    if len(replies) != 1 or not replies[0]["success"]:
        raise RuntimeError(f"Unexpected get_entries response: {replies}")
    ids = {entry["id"] for entry in entries[1:]}
    saved = [row for row in replies[0]["data"]["entries"] if row.get("id") in ids]
    return entries[1:], saved


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pi", type=Path)
    parser.add_argument("rust", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="session-surrogates-") as directory:
        for name, binary in [("Pi", args.pi), ("Rust", args.rust)]:
            expected, actual = replay(binary.resolve(strict=True), Path(directory) / name)
            if actual != expected:
                raise SystemExit(f"{name} replay differs. Expected {json.dumps(expected)}, received {json.dumps(actual)}")
            print(f"{name} preserved message content, opaque keys, entry order and parent IDs")


if __name__ == "__main__":
    main()
