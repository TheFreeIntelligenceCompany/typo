"""Run one matched batch. The model gateway must be reachable as inference."""

import argparse
import json
from pathlib import Path
import subprocess
import uuid
import time


def docker(*args, **kw):
    return subprocess.run(["docker", *map(str, args)], check=True, **kw)


def run(a):
    dest = a.out.resolve()
    dest.mkdir(parents=True, exist_ok=False)
    cases = a.cases.split(",")
    container = "pytest-eval-" + uuid.uuid4().hex[:10]
    mounts = []
    for host, target in [
        (a.typo, "/opt/typo"),
        (a.pi, "/opt/pi"),
        (a.opencode, "/opt/opencode"),
        (Path(__file__).with_name("worker.py"), "/runner.py"),
    ]:
        mounts += ["-v", str(host.resolve()) + ":" + target + ":ro"]
    docker(
        "run",
        "-d",
        "--name",
        container,
        "--network",
        a.network,
        "-e",
        "BENCH_GATEWAY=" + a.gateway,
        "--cpus=4",
        "--memory",
        a.memory,
        "--memory-swap",
        a.memory,
        "--pids-limit=1536",
        *(["--cap-add=SYS_PTRACE", "-e", "BENCH_PROFILE=1"] if a.profile else []),
        *mounts,
        a.image,
        "sleep",
        "infinity",
        stdout=subprocess.DEVNULL,
    )
    try:
        for i, case in enumerate(cases):
            data = a.fixtures / case
            task = json.loads((data / "case.json").read_text())["task"]
            docker("exec", container, "useradd", "-m", "-u", str(12000 + i), case)
            home = "/home/" + case
            docker("exec", container, "chmod", "700", home)
            docker("exec", container, "mkdir", home + "/repo")
            with (data / "parent.tar").open("rb") as archive:
                docker(
                    "exec",
                    "-i",
                    container,
                    "tar",
                    "xf",
                    "-",
                    "-C",
                    home + "/repo",
                    stdin=archive,
                )
            docker(
                "exec",
                "-i",
                container,
                "tee",
                home + "/task.txt",
                input=task.encode(),
                stdout=subprocess.DEVNULL,
            )
        since = int(time.time())
        docker(
            "exec", container, "python", "/runner.py", a.arm, a.width, a.timeout, *cases
        )
        docker("cp", container + ":/evidence/.", dest)
        path = dest / "metrics.json"
        metrics = json.loads(path.read_text())
        metrics.update(
            memory_limit=a.memory,
            cpus=4,
            image_id=subprocess.check_output(
                ["docker", "inspect", "-f", "{{.Image}}", container], text=True
            ).strip(),
        )
        if a.gateway_container:
            ip = subprocess.check_output(
                [
                    "docker",
                    "inspect",
                    "-f",
                    "{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}",
                    container,
                ],
                text=True,
            ).strip()
            logs = subprocess.check_output(
                ["docker", "logs", "--since", str(since), a.gateway_container],
                text=True,
            )
            events = []
            malformed = 0
            for line in logs.splitlines():
                if not line.startswith("{"):
                    continue
                # Accommodate gateways whose concurrent writers joined two records.
                while line:
                    try:
                        event, used = json.JSONDecoder().raw_decode(line)
                    except ValueError:
                        malformed += 1
                        break
                    events.append(event)
                    line = line[used:].lstrip()
            metrics["malformed_timing_records"] = malformed
            calls = [
                e
                for e in events
                if e.get("client") == ip and e.get("start", 0) >= since
            ]
            (dest / "model-timing.json").write_text(json.dumps(calls, indent=2) + "\n")
        path.write_text(json.dumps(metrics, indent=2) + "\n")
    finally:
        docker("rm", "-f", container, stdout=subprocess.DEVNULL)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for arg in ("typo", "opencode", "pi", "fixtures", "out"):
        p.add_argument("--" + arg, type=Path, required=True)
    p.add_argument(
        "--arm", choices=["typo", "pi", "opencode", "claude", "codex"], required=True
    )
    p.add_argument("--image", default="typo-ci-repair:1")
    p.add_argument("--network", default="typo-eval-private")
    p.add_argument("--gateway", default="http://inference:8080")
    p.add_argument("--gateway-container")
    p.add_argument("--cases", default="positions,fixtures,imports,approx")
    p.add_argument("--memory", default="6g")
    p.add_argument("--width", type=int, default=4)
    p.add_argument("--timeout", type=int, default=240)
    p.add_argument(
        "--profile",
        action="store_true",
        help="Record process PSS and cgroup categories at sampled peaks",
    )
    run(p.parse_args())
