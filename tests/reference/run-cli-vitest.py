#!/usr/bin/env python3
"""Replay a pinned subprocess-based Vitest suite against each installed CLI."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile


# The developer's own credentials and settings must not reach this script.
# `TYPO_AGENT_DIR` outranks `PI_CODING_AGENT_DIR` (`resources::agent_dir`) and `TYPO_OFFLINE` is
# honoured beside `PI_OFFLINE` (`resources::offline`), so both are dropped rather than pinned.
# Names are matched by shape, not listed: thirty key-shaped variables exist today. Tracked in #140.
def _inherited():
    return {k: v for k, v in os.environ.items()
            if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                "_CREDENTIALS", "_BASE_URL"))
                    or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                     "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                    or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))}

HERE = Path(__file__).resolve().parent


def replay(upstream, suite, executable, report):
    package = upstream / "packages/coding-agent"
    env = dict(_inherited(), PI_SUITE_BINARY=str(executable.resolve(strict=True)))
    config = report.parent / "vitest.config.mts"
    config.write_text(
        "import base from " + json.dumps(str(package / "vitest.config.ts")) + ";\n"
        "export default {...base, test:{...base.test, setupFiles:["
        "...(base.test.setupFiles ?? [])," + json.dumps(str(HERE / "vitest-cli-setup.mjs")) + "]}};\n"
    )
    command = ["node", upstream / "node_modules/vitest/vitest.mjs", "run",
               suite.relative_to(package), "--config", config,
               "--maxWorkers=1", "--reporter=json", "--outputFile=" + str(report)]
    status = subprocess.run(command, cwd=package, env=env).returncode
    if not report.exists():
        raise RuntimeError(f"Vitest exited {status} without a report")
    results = json.loads(report.read_text())["testResults"]
    if len(results) != 1 or Path(results[0]["name"]).resolve() != suite:
        raise ValueError("Vitest did not execute exactly the requested suite")
    cases = results[0]["assertionResults"]
    for case in cases:
        if case["status"] != "passed":
            print(case["fullName"], case["status"], *case.get("failureMessages", []), flush=True)
    if status or not cases or any(case["status"] != "passed" for case in cases):
        raise RuntimeError(f"{executable.name} did not pass all upstream assertions")
    return [case["fullName"] for case in cases]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("upstream", "suite", "pi", "rust"):
        parser.add_argument(field, type=Path)
    args = parser.parse_args()
    upstream, suite = args.upstream.resolve(), args.suite.resolve()
    with tempfile.TemporaryDirectory(prefix="pi-cli-vitest-") as tmp:
        names = replay(upstream, suite, args.pi, Path(tmp) / "pi.json")
        rust_names = replay(upstream, suite, args.rust, Path(tmp) / "rust.json")
        if names != rust_names or len(names) != len(set(names)):
            raise ValueError("Suite case identities differ or are ambiguous")
        for name in names:
            print("PASS", name)


if __name__ == "__main__":
    main()
