"""Verify controls and recorded source patches in fresh offline containers."""

import argparse
import json
from pathlib import Path
import subprocess


def check(image, case, revision, patch=None):
    args = [
        "docker",
        "run",
        "--rm",
        "--network=none",
        "--cpus=2",
        "--memory=1g",
        "--pids-limit=256",
        "--user=65534:65534",
        "--cap-drop=ALL",
        "--security-opt=no-new-privileges",
        "--read-only",
        "--tmpfs",
        "/tmp:rw,exec,size=512m",
        "-e",
        "HOME=/tmp",
        "-v",
        str(Path(__file__).with_name("grade.py").resolve()) + ":/grade.py:ro",
    ]
    for name in (revision + ".tar", "case.json", "tests.py"):
        args += ["-v", str((case / name).resolve()) + ":/case/" + name + ":ro"]
    if patch:
        args += ["-v", str(patch.resolve()) + ":/candidate.patch:ro"]
    args += [image, "python", "/grade.py", "/case", revision]
    if patch:
        args.append("/candidate.patch")
    result = subprocess.run(args, capture_output=True, text=True, timeout=180)
    if (
        result.returncode not in (0, 1)
        or " passed" not in result.stdout
        and " failed" not in result.stdout
    ):
        raise RuntimeError((result.stdout + result.stderr)[-2500:])
    return result.returncode == 0, result.stdout.strip().splitlines()[-1]


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("fixtures", type=Path)
    p.add_argument("--results", type=Path)
    p.add_argument("--image", default="typo-ci-repair:1")
    p.add_argument("--record", action="store_true")
    a = p.parse_args()
    for case in sorted(a.fixtures.iterdir()):
        for revision, want in [("parent", False), ("gold", True)]:
            ok, summary = check(a.image, case, revision)
            print(case.name, revision, summary, flush=True)
            if ok != want:
                raise SystemExit("control did not discriminate")
    if not a.results:
        return
    for path in sorted(a.results.glob("*/metrics.json")):
        metrics = json.loads(path.read_text())
        for job in metrics["jobs"]:
            case = job["case"]
            ok, summary = check(
                a.image, a.fixtures / case, "parent", path.parent / (case + ".patch")
            )
            print(path.parent.name, case, summary, flush=True)
            if a.record:
                job.update(accepted=ok, test_summary=summary)
            elif job["accepted"] != ok:
                raise SystemExit("grade disagrees with recorded outcome")
        if a.record:
            path.write_text(json.dumps(metrics, indent=2) + "\n")


if __name__ == "__main__":
    main()
