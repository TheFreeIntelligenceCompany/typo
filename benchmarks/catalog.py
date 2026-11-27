"""Compare release binaries on local, single-provider catalog workloads (macOS or Linux)."""
import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time


def sample(executable, args, directory, env):
    with tempfile.TemporaryFile() as stdin, tempfile.TemporaryFile() as stdout, tempfile.TemporaryFile() as stderr:
        rpc = "--mode" in args
        if rpc:
            stdin.write(b'{"type":"get_state","id":"s"}\n{"type":"get_available_models","id":"m"}\n')
            stdin.seek(0)
        start = time.perf_counter()
        proc = subprocess.Popen([executable, *args], cwd=directory, env=env,
                                stdin=stdin, stdout=stdout, stderr=stderr)
        _, status, usage = os.wait4(proc.pid, 0)
        elapsed = (time.perf_counter() - start) * 1000
        proc.returncode = os.waitstatus_to_exitcode(status)
        if proc.returncode:
            stderr.seek(0)
            raise RuntimeError(stderr.read().decode())
        stdout.seek(0)
        result = stdout.read()
        if rpc:
            responses = {row["id"]: row["data"] for row in map(json.loads, result.splitlines())
                         if row.get("type") == "response" and row.get("success")}
            model = responses["s"]["model"]
            models = responses["m"]["models"]
            selected_id = (args[args.index("--model") + 1].split("/", 1)[1]
                           if "--model" in args else "openai/gpt-oss-120b")
            if (model["id"] != selected_id or model["provider"] != "groq"
                    or model not in models or any(m["provider"] != "groq" for m in models)):
                raise ValueError(f"Unexpected selection or catalog for groq/{selected_id}")
            result = (model, models)
        elif b"groq" not in result:
            raise ValueError("No Groq models listed")
        peak_mib = usage.ru_maxrss / (1048576 if sys.platform == "darwin" else 1024)
        cpu_ms = (usage.ru_utime + usage.ru_stime) * 1000
        return result, (elapsed, peak_mib, cpu_ms)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--runs", type=int, default=15)
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be positive")
    commands = [args.reference.resolve(), args.candidate.resolve()]
    rpc = ["--offline", "--mode", "rpc", "--no-session"]
    workloads = [
        ("List models", ["--offline", "--list-models"]),
        ("RPC default", rpc),
        ("RPC explicit", [*rpc, "--model", "groq/llama-3.3-70b-versatile"]),
    ]
    with tempfile.TemporaryDirectory() as temp:
        directory = Path(temp)
        env = dict(PATH=os.environ["PATH"], HOME=temp, PI_CODING_AGENT_DIR=str(directory / "agent"),
                   PI_OFFLINE="1", NO_COLOR="1", GROQ_API_KEY="fixture")
        for label, arguments in workloads:
            expected = None
            samples = [[], []]
            for run in range(args.runs + 1):
                for index in ([0, 1] if run % 2 == 0 else [1, 0]):
                    result, metrics = sample(commands[index], arguments, directory, env)
                    if expected is None:
                        expected = result
                    elif result != expected:
                        raise ValueError(f"Different catalog or selected model for {label}")
                    if run:
                        samples[index].append(metrics)
            for name, data in zip(["reference", "candidate"], samples):
                wall, rss, cpu = map(statistics.median, zip(*data))
                print(f"{label}, {name}, median of {args.runs}: {wall:.2f} ms wall, "
                      f"{rss:.2f} MiB peak RSS, {cpu:.2f} ms CPU", flush=True)


if __name__ == "__main__":
    main()
