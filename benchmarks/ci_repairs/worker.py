"""Inside a network-isolated Linux worker; each CLI gets its own Unix user."""

import concurrent.futures
import json
import os
from pathlib import Path
import pwd
import shutil
import signal
import subprocess
import sys
import time

arm, width, timeout = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
endpoint = os.environ.get("BENCH_GATEWAY", "http://inference:8080")
model = "deepseek-v4.1-flash-1017"
cg = Path("/sys/fs/cgroup")


def stat(file, key):
    return int(dict(line.split() for line in (cg / file).read_text().splitlines())[key])


def configure(home):
    profile = home / "profile"
    profile.mkdir()
    providers = {
        "providers": {
            "arena": {
                "api": "openai-completions",
                "baseUrl": endpoint + "/v1",
                "apiKey": "benchmark",
                "models": [
                    {
                        "id": model,
                        "name": model,
                        "reasoning": True,
                        "contextWindow": 1048576,
                        "maxTokens": 131072,
                    }
                ],
            }
        }
    }
    (profile / "models.json").write_text(json.dumps(providers))
    cfg = home / ".config/opencode"
    cfg.mkdir(parents=True)
    (cfg / "opencode.json").write_text(
        json.dumps(
            {
                "provider": {
                    "arena": {
                        "npm": "@ai-sdk/openai-compatible",
                        "name": "benchmark",
                        "options": {"baseURL": endpoint + "/v1", "apiKey": "benchmark"},
                        "models": {
                            model: {"limit": {"context": 1048576, "output": 131072}}
                        },
                    }
                }
            }
        )
    )
    codex = home / ".codex"
    codex.mkdir()
    (codex / "config.toml").write_text(
        'model_provider="arena"\n[model_providers.arena]\nname="benchmark"\nbase_url="'
        + endpoint
        + '/v1"\nwire_api="responses"\n'
    )
    return dict(
        HOME=str(home),
        PATH=os.environ["PATH"],
        TMPDIR=str(home / "tmp"),
        PI_CODING_AGENT_DIR=str(profile),
        TYPO_AGENT_DIR=str(profile),
        PYTEST_DISABLE_PLUGIN_AUTOLOAD="1",
        ANTHROPIC_BASE_URL=endpoint,
        ANTHROPIC_AUTH_TOKEN="benchmark",
        CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1",
        DISABLE_AUTOUPDATER="1",
        PYTHONDONTWRITEBYTECODE="1",
        GIT_CONFIG_NOSYSTEM="1",
        LANG="C.UTF-8",
    )


def args():
    if arm == "typo":
        return [
            "/opt/typo",
            "--offline",
            "--no-session",
            "--provider",
            "arena",
            "--model",
            model,
            "-p",
        ]
    if arm == "pi":
        return [
            "/opt/pi/pi",
            "--no-session",
            "--provider",
            "arena",
            "--model",
            model,
            "-p",
        ]
    if arm == "opencode":
        return [
            "/opt/opencode",
            "run",
            "--standalone",
            "--model=arena/" + model,
            "--auto",
            "--",
        ]
    if arm == "codex":
        return [
            "codex",
            "exec",
            "--ephemeral",
            "--dangerously-bypass-approvals-and-sandbox",
            "--skip-git-repo-check",
            "-m",
            model,
        ]
    if arm == "claude":
        return [
            "claude",
            "-p",
            "--no-session-persistence",
            "--permission-mode",
            "bypassPermissions",
            "--strict-mcp-config",
            "--model",
            "deepseek/" + model,
        ]
    raise ValueError(arm)


def prepare(case):
    user = pwd.getpwnam(case)
    home = Path(user.pw_dir)
    repo = home / "repo"
    (home / "tmp").mkdir()
    env = configure(home)
    env.update(PYTHONPATH=str(repo / "src"), USER=case, LOGNAME=case)
    if (repo / "src/_pytest").is_dir():
        shutil.copyfile(
            "/opt/venv/lib/python3.11/site-packages/_pytest/_version.py",
            repo / "src/_pytest/_version.py",
        )
    subprocess.run(["chown", "-R", case + ":" + case, home], check=True)
    options = dict(
        cwd=repo, env=env, user=user.pw_uid, group=user.pw_gid, extra_groups=[]
    )
    for command in [
        ["git", "init", "-q"],
        ["git", "add", "src"],
        [
            "git",
            "-c",
            "user.name=bench",
            "-c",
            "user.email=bench@example.invalid",
            "commit",
            "-qm",
            "Baseline",
        ],
    ]:
        subprocess.run(command, check=True, **options)
    prompt = (
        (home / "task.txt").read_text()
        + " Implement the fix in src. You may run local tests using /opt/venv/bin/python -m pytest -p pytester -o addopts= . Work offline."
    )
    return case, options, prompt


cli_pids = set()


def memory_snapshot():
    # Each assignment owns a private UID. Only the CLI PID itself is counted
    # as harness memory; its children are grouped by Linux process name.
    groups = {}
    disappeared = 0
    for proc in Path("/proc").glob("[0-9]*"):
        try:
            if not 12000 <= proc.stat().st_uid < 12000 + len(items):
                continue
            label = (
                "harness"
                if int(proc.name) in cli_pids
                else (proc / "comm").read_text().strip()
            )
            rollup = (proc / "smaps_rollup").read_text().splitlines()
            kib = int(
                next(line.split()[1] for line in rollup if line.startswith("Pss:"))
            )
            groups[label] = groups.get(label, 0) + 1024 * kib
        except (FileNotFoundError, ProcessLookupError):
            disappeared += 1
    mem = dict(line.split() for line in (cg / "memory.stat").read_text().splitlines())
    return dict(
        seconds=round(time.monotonic() - start, 3),
        process_pss_bytes=groups,
        current_bytes=int((cg / "memory.current").read_text()),
        disappeared=disappeared,
        cgroup_bytes={k: int(mem[k]) for k in ("anon", "file", "kernel")},
    )


def run(item):
    case, options, prompt = item
    started = time.monotonic()
    with (out / (case + ".log")).open("wb") as log:
        proc = subprocess.Popen(
            args() + [prompt],
            stdout=log,
            stderr=subprocess.STDOUT,
            start_new_session=True,
            **options,
        )
        cli_pids.add(proc.pid)
        try:
            status = proc.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            os.killpg(proc.pid, signal.SIGKILL)
            proc.wait()
            status = 124
    return dict(
        case=case,
        exit=status,
        queue_s=round(started - start, 3),
        finish_s=round(time.monotonic() - start, 3),
    )


# Login shells started by some CLIs reset PATH. Provide the same installed
# interpreter to shell tools regardless of the shell startup mode.
for binary in ("python", "python3", "pytest"):
    alias = Path("/usr/local/bin") / binary
    if not alias.exists():
        alias.symlink_to(Path("/opt/venv/bin") / binary)
out = Path("/evidence")
out.mkdir(mode=0o700)
items = [prepare(case) for case in sys.argv[4:]]


def pressure_usec():
    line = (cg / "memory.pressure").read_text().splitlines()[0]
    return int(dict(field.split("=") for field in line.split()[1:])["total"])


baseline = int((cg / "memory.current").read_text())
pressure = pressure_usec()
cap_hits = stat("memory.events", "max")
cpu = stat("cpu.stat", "usage_usec")
oom = stat("memory.events", "oom_kill")
peak = 0
anon = 0
wall_start = time.time()
start = time.monotonic()
profile = os.environ.get("BENCH_PROFILE") == "1"
samples = []
next_sample = start
with concurrent.futures.ThreadPoolExecutor(max_workers=width) as pool:
    futures = [pool.submit(run, item) for item in items]
    while not all(f.done() for f in futures):
        if profile and time.monotonic() >= next_sample:
            samples.append(memory_snapshot())
            next_sample = time.monotonic() + 0.25
        peak = max(peak, int((cg / "memory.current").read_text()))
        anon = max(anon, stat("memory.stat", "anon"))
        time.sleep(0.1)
rows = [f.result() for f in futures]
metrics = dict(
    arm=arm,
    width=width,
    started_at=wall_start,
    timeout_s=timeout,
    wall_s=round(time.monotonic() - start, 3),
    baseline_bytes=baseline,
    memory_cap_events=stat("memory.events", "max") - cap_hits,
    memory_pressure_s=round((pressure_usec() - pressure) / 1e6, 3),
    peak_bytes=peak,
    peak_anon_bytes=anon,
    cpu_s=round((stat("cpu.stat", "usage_usec") - cpu) / 1e6, 3),
    oom_kills=stat("memory.events", "oom_kill") - oom,
    jobs=rows,
)
if samples:
    (out / "memory-samples.jsonl").write_text(
        "".join(json.dumps(row) + "\n" for row in samples)
    )
(out / "metrics.json").write_text(json.dumps(metrics, indent=2) + "\n")
for case, options, _ in items:
    # Include new source files as well as edits to the baseline.
    subprocess.run(["git", "add", "-N", "--", "src"], check=True, **options)
    patch = subprocess.check_output(["git", "diff", "--", "src"], **options)
    (out / (case + ".patch")).write_bytes(patch)
