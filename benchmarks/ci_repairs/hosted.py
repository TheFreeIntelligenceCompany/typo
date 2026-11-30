"""Run one counterbalanced block on a single four-CPU GitHub-hosted runner."""

import argparse
import json
from pathlib import Path
import subprocess
import sys

MIXED = [
    "positions",
    "macros",
    "fixtures",
    "awaiting",
    "imports",
    "inheritance",
    "approx",
    "pickling",
]
ORDER = ["pi", "claude", "opencode", "typo", "codex"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("block", choices=["roomy-a", "roomy-b", "pressure", "recent"])
    parser.add_argument("workspace", type=Path)
    args = parser.parse_args()
    root = args.workspace
    cases = MIXED
    arms = ORDER
    memory = "6g"
    if args.block == "roomy-b":
        cases = list(reversed(cases))
        arms = list(reversed(arms))
    elif args.block == "pressure":
        arms = ["codex", "typo", "opencode", "claude", "pi"]
        memory = "1536m"
    elif args.block == "recent":
        arms = ["typo", "codex", "pi", "opencode", "claude"]
        cases = ["wrapping", "inputecho", "invocation"]
    for arm in arms:
        width = len(cases)
        while True:
            name = f"hosted-{args.block}-w{width}-{arm}"
            out = root / "results" / name
            print(f"Running {name}", flush=True)
            subprocess.run(
                [
                    sys.executable,
                    Path(__file__).with_name("run.py"),
                    "--arm",
                    arm,
                    "--image",
                    "typo-ci-repair:2",
                    "--typo",
                    root / "bin/typo",
                    "--pi",
                    root / "bin/pi",
                    "--opencode",
                    root / "bin/opencode",
                    "--fixtures",
                    root / "fixtures",
                    "--gateway-container",
                    "repair-model",
                    "--out",
                    out,
                    "--memory",
                    memory,
                    "--cases",
                    ",".join(cases),
                    "--width",
                    str(width),
                ],
                check=True,
            )
            metrics = json.loads((out / "metrics.json").read_text())
            if not metrics["oom_kills"] or width == 1:
                break
            width //= 2


if __name__ == "__main__":
    main()
