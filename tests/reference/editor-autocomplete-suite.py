"""Run every pinned autocomplete assertion on the original provider and native Rust menu."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
REPORT = HERE / "upstream-suites/S3bc95ad3f1.json"


def main():
    suite, binary = (Path(p).resolve(strict=True) for p in sys.argv[1:])
    expected = [row["title"] for row in json.loads(REPORT.read_text())["cases"]]
    env = dict(os.environ, PI_COMPLETION_SUITE=str(suite), PI_COMPLETION_TESTS=str(binary))
    env.pop("NODE_TEST_CONTEXT", None)
    if not shutil.which("fd"):
        agent_dir = Path(env.get("PI_CODING_AGENT_DIR", Path.home() / ".pi" / "agent")).expanduser()
        managed_bin = agent_dir / "bin"
        if shutil.which("fd", path=str(managed_bin)):
            env["PATH"] = os.pathsep.join((str(managed_bin), env.get("PATH", "")))

    for label, args in (("Pi", []), ("Rust", ["--import", str(HERE / "editor-autocomplete-suite.mjs")])):
        run = subprocess.run(["node", *args, "--test", "--test-reporter=tap", str(suite)],
                             cwd=suite.parents[1], env=env, capture_output=True, text=True)
        if run.returncode:
            raise SystemExit(run.stdout + run.stderr)
        passed = re.findall(r"^\s*ok \d+ - (.+)$", run.stdout, re.MULTILINE)
        observed = [title for title in passed if title in expected]
        count = re.search(r"^# pass (\d+)$", run.stdout, re.MULTILINE)
        if observed != expected or not count or int(count[1]) != len(expected):
            missing = [title for title in expected if title not in observed]
            raise SystemExit(f"{label} ran {len(observed)}/{len(expected)} expected cases. "
                             f"Ensure fd is on PATH. Missing or out of order: {missing}")
        print(f"{label} passed all {len(expected)} named assertions")


if __name__ == "__main__":
    main()
