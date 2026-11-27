"""Compare two installed Pi-compatible CLI executables on offline workloads."""
import argparse
import base64
import json
import os
from pathlib import Path
import re
import statistics
import subprocess
import sys
import tempfile
import time


def fixture(directory):
    stamp = "2026-01-01T00:00:00.000Z"
    rows = [dict(type="session", version=3, id="benchmark", timestamp=stamp,
                 cwd=str(directory))]
    parent = None
    for i in range(1000):
        entry_id = f"{i:08x}"
        message = dict(role="user", timestamp=1767225600000,
                       content=[dict(type="text", text=f"Benchmark message {i}")])
        rows.append(dict(type="message", id=entry_id, parentId=parent,
                         timestamp=stamp, message=message))
        parent = entry_id
    (directory / "session.jsonl").write_text(
        "".join(json.dumps(row) + "\n" for row in rows), encoding="utf-8")
    return rows


def measure(command, arguments, directory, env, expected, peak_rss=False):
    invocation = [command, *arguments]
    if peak_rss:
        if sys.platform == "darwin":
            invocation = ["/usr/bin/time", "-l", *invocation]
        else:
            invocation = ["/usr/bin/time", "-f", "pi-benchmark-peak-kib %M", "--", *invocation]
        env = dict(env, LC_ALL="C")
    output = directory / "export.html"
    output.unlink(missing_ok=True)
    start = time.perf_counter_ns()
    rpc = arguments[0] == "--mode"
    stdin = b'{"type":"get_state","id":"benchmark"}\n' if rpc else None
    result = subprocess.run(invocation, cwd=directory, env=env,
                            input=stdin, capture_output=True, check=True, timeout=30)
    elapsed = (time.perf_counter_ns() - start) / 1e6
    if arguments[0] == "--version":
        if not re.fullmatch(rb"\d+\.\d+\.\d+[^\s]*", result.stdout.strip()):
            raise ValueError(f"Unexpected version output from {command}")
    elif rpc:
        replies = [json.loads(line) for line in result.stdout.splitlines()]
        state = next(r for r in replies if r.get("id") == "benchmark")
        data = state["data"]
        if (state["type"] != "response" or not state["success"]
                or data["model"]["provider"] != "openrouter"
                or data["model"]["id"] != "openai/gpt-4o-mini"
                or data["isStreaming"] or data["messageCount"] != 0):
            raise ValueError(f"Unexpected get_state response from {command}")
    else:
        match = re.search(rb'<script id="session-data"[^>]*>([^<]+)</script>',
                          output.read_bytes())
        if not match:
            raise ValueError(f"Missing transcript in export from {command}")
        data = json.loads(base64.b64decode(match[1]))
        if ([data["header"], *data["entries"]] != expected
                or data["leafId"] != expected[-1]["id"]):
            raise ValueError(f"Exported transcript differs from input for {command}")
    if not peak_rss:
        return elapsed
    if sys.platform == "darwin":
        pattern, divisor = rb"^\s*(\d+)\s+maximum resident set size", 1048576
    else:
        pattern, divisor = rb"^pi-benchmark-peak-kib (\d+)$", 1024
    match = re.search(pattern, result.stderr, re.M)
    if match is None:
        raise ValueError(f"Missing peak RSS from /usr/bin/time for {command}")
    return elapsed, int(match[1]) / divisor


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--runs", type=int, default=11)
    parser.add_argument("--peak-rss", action="store_true",
                        help="also record peak resident memory using /usr/bin/time")
    args = parser.parse_args()
    if args.peak_rss and sys.platform != "darwin" and not sys.platform.startswith("linux"):
        parser.error("--peak-rss requires macOS or Linux")
    if args.runs < 1:
        parser.error("--runs must be positive")
    commands = [args.reference.resolve(), args.candidate.resolve()]
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp)
        expected = fixture(directory)
        workloads = [
            ("Version", ["--version"]),
            ("HTML export", ["--export", "session.jsonl", "export.html"]),
            ("RPC start, get_state and exit", ["--mode", "rpc", "--no-session",
                                               "--model", "openrouter/openai/gpt-4o-mini"]),
        ]
        for label, arguments in workloads:
            samples = [[], []]
            memory = [[], []]
            for run in range(args.runs + 1):
                for index in ([0, 1] if run % 2 == 0 else [1, 0]):
                    profile = directory / str(index)
                    profile.mkdir(exist_ok=True)
                    env = dict(PATH=os.environ["PATH"], HOME=str(profile),
                               PI_CODING_AGENT_DIR=str(profile / "agent"),
                               PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1", NO_COLOR="1",
                               OPENROUTER_API_KEY="fixture")
                    measurement = measure(commands[index], arguments, directory, env, expected,
                                          peak_rss=args.peak_rss)
                    if run:
                        if args.peak_rss:
                            ms, rss = measurement
                            memory[index].append(rss)
                        else:
                            ms = measurement
                        samples[index].append(ms)
            ref, rust = map(statistics.median, samples)
            print(f"{label} median of {args.runs}: reference {ref:.2f} ms, "
                  f"candidate {rust:.2f} ms ({ref / rust:.1f}x)", flush=True)
            if args.peak_rss:
                ref_rss, rust_rss = map(statistics.median, memory)
                print(f"{label} peak RSS median: reference {ref_rss:.2f} MiB, "
                      f"candidate {rust_rss:.2f} MiB", flush=True)


if __name__ == "__main__":
    main()
