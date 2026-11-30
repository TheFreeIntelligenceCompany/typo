"""Replay one source-only candidate against the upstream regression selection."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def grade(case, snapshot, patch=None):
    manifest = json.loads((case / "case.json").read_text())
    with tempfile.TemporaryDirectory() as tmp:
        repo = Path(tmp)
        subprocess.run(
            ["tar", "xf", case / (snapshot + ".tar"), "-C", repo], check=True
        )
        if patch and patch.stat().st_size:
            subprocess.run(
                ["git", "apply", "--include=src/**", str(patch.resolve())],
                cwd=repo,
                check=True,
            )
        shutil.copyfile(case / "tests.py", repo / manifest["tests"])
        if (repo / "src/_pytest").is_dir():
            shutil.copyfile(
                Path(sys.prefix)
                / "lib"
                / f"python{sys.version_info.major}.{sys.version_info.minor}"
                / "site-packages/_pytest/_version.py",
                repo / "src/_pytest/_version.py",
            )
        env = dict(
            os.environ,
            PYTHONPATH=str(repo / "src"),
            PYTEST_DISABLE_PLUGIN_AUTOLOAD="1",
            PYTHONDONTWRITEBYTECODE="1",
        )
        result = subprocess.run(
            [
                sys.executable,
                "-m",
                "pytest",
                "-q",
                "-p",
                "pytester",
                "--tb=line",
                "-o",
                "addopts=",
                manifest["tests"],
                "-k",
                manifest["selection"],
            ],
            cwd=repo,
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            timeout=150,
        )
        return result.returncode, result.stdout


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("case", type=Path)
    p.add_argument("snapshot", choices=["parent", "gold"])
    p.add_argument("patch", nargs="?", type=Path)
    args = p.parse_args()
    code, log = grade(args.case, args.snapshot, args.patch)
    print(log)
    sys.exit(code)
