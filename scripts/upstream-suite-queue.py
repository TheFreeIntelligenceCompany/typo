#!/usr/bin/env python3
"""List whole Pi 1.0.0 suites for workers, with stable IDs across queue restarts."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import re
import subprocess

PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
PILOTS = {
    "packages/tui/test/fuzzy.test.ts": "D1",
    "packages/coding-agent/test/model-resolver.test.ts": "D2",
    "packages/tui/test/markdown.test.ts": "D3",
}
# Prioritize substantial deterministic suites that exercise different Rust modules.
FIRST = [
    "packages/tui/test/keys.test.ts", "packages/coding-agent/test/package-manager.test.ts",
    "packages/ai/test/openai-completions-tool-choice.test.ts",
    "packages/coding-agent/test/settings-manager.test.ts", "packages/ai/test/context-overflow.test.ts",
    "packages/tui/test/stdin-buffer.test.ts", "packages/coding-agent/test/tools.test.ts",
    "packages/agent/test/agent-loop.test.ts", "packages/ai/test/models-runtime.test.ts",
    "packages/tui/test/autocomplete.test.ts",
]


def get_queue(upstream, repo):
    revision = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if revision != PIN:
        raise ValueError(f"Expected Pi 1.0.0 at {PIN}, found {revision}")
    counts = Counter()
    for line in (repo / "docs/unverified-upstream-cases.txt").read_text().splitlines():
        match = re.fullmatch(r"(packages/.+\.test\.ts):\d+ :: .+", line)
        if not match:
            raise ValueError(f"Invalid pending case {line!r}")
        counts[match[1]] += 1
    all_paths = {p.relative_to(upstream).as_posix() for package in ("coding-agent", "agent", "ai", "tui")
                 for p in (upstream / "packages" / package / "test").rglob("*.test.ts")}
    if not all_paths or counts.keys() - all_paths:
        raise ValueError("Upstream tree and pending case inventory disagree")
    # Keep suites with zero remaining literal titles in the backlog for generated cases.
    priority = {path: n for n, path in enumerate([*PILOTS, *FIRST])}
    paths = sorted(all_paths, key=lambda p: (priority.get(p, len(priority)), -counts[p], p))
    rows = []
    for path in paths:
        label = PILOTS.get(path, "S" + hashlib.sha256(path.encode()).hexdigest()[:10])
        rows.append({"id": label, "suite": path, "pending_literal_cases": counts[path]})
    if len({row["id"] for row in rows}) != len(rows):
        raise ValueError("Duplicate suite assignment ID")
    return rows


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", type=Path, required=True)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[1])
    args = parser.parse_args()
    for row in get_queue(args.upstream.resolve(), args.repo.resolve()):
        print(json.dumps(row))
