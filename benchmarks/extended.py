#!/usr/bin/env python3
"""Extended release workloads: large-session RPC resume and loopback agent run.

Usage: python3 benchmarks/extended.py /path/to/pi /path/to/pi-port [--runs N]

Both workloads are offline and deterministic apart from wall time. The resume
workload writes a 20,000-message Pi v3 session, opens it over RPC, and reads
the transcript back with get_messages. The loopback workload serves an
OpenAI-compatible chat-completions endpoint on 127.0.0.1 that first requests
a read tool call and then returns final text; each CLI must execute the tool
and finish with the same reply. Peak RSS uses /usr/bin/time like cli.py.
Raw per-run samples are printed, not only medians, so noisy runs stay visible.
"""
import argparse
import http.server
import json
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import threading
import time


def large_session(directory, count=20_000):
    stamp = "2026-01-01T00:00:00.000Z"
    rows = [dict(type="session", version=3, id="extended", timestamp=stamp,
                 cwd=str(directory))]
    parent = None
    for i in range(count):
        entry_id = f"{i:08x}"
        rows.append(dict(type="message", id=entry_id, parentId=parent,
                         timestamp=stamp,
                         message=dict(role="user", timestamp=1767225600000,
                                      content=[dict(type="text",
                                                    text=f"Benchmark message {i}")])))
        parent = entry_id
    path = directory / "large.jsonl"
    path.write_text("".join(json.dumps(r) + "\n" for r in rows), encoding="utf-8")
    return path, count


def timed_run(command, args, directory, env, stdin, peak_rss=False):
    invocation = [str(command), *args]
    if peak_rss:
        if sys.platform == "darwin":
            invocation = ["/usr/bin/time", "-l", *invocation]
        else:
            invocation = ["/usr/bin/time", "-f", "pi-benchmark-peak-kib %M", "--", *invocation]
        env = dict(env, LC_ALL="C")
    start = time.perf_counter_ns()
    result = subprocess.run(invocation, cwd=directory, env=env, input=stdin,
                            capture_output=True, timeout=120)
    elapsed = (time.perf_counter_ns() - start) / 1e6
    if result.returncode != 0:
        raise RuntimeError(f"{command} failed: {result.stderr.decode(errors='replace')[:500]}")
    rss = None
    if peak_rss:
        if sys.platform == "darwin":
            pattern, divisor = rb"^\s*(\d+)\s+maximum resident set size", 1048576
        else:
            pattern, divisor = rb"^pi-benchmark-peak-kib (\d+)$", 1024
        match = re.search(pattern, result.stderr, re.M)
        if match is None:
            raise ValueError(f"Missing peak RSS from /usr/bin/time for {command}")
        rss = int(match[1]) / divisor
    return elapsed, rss, result.stdout


def resume_workload(command, session, count, directory, env, peak_rss):
    stdin = b'{"type":"get_state","id":"s"}\n{"type":"get_messages","id":"m"}\n'
    ms, rss, stdout = timed_run(command, ["--mode", "rpc", "--session", str(session),
                                          "--model", "openrouter/openai/gpt-4o-mini"],
                                directory, env, stdin, peak_rss)
    replies = {r["id"]: r for r in map(json.loads, stdout.splitlines())
               if r.get("type") == "response"}
    if not replies.get("s", {}).get("success"):
        raise ValueError(f"Resume get_state failed from {command}")
    messages = replies["m"]["data"]["messages"]
    if len(messages) != count or messages[-1]["content"][0]["text"] != f"Benchmark message {count - 1}":
        raise ValueError(f"Resume returned {len(messages)} messages from {command}")
    return ms, rss


class LoopbackProvider(http.server.BaseHTTPRequestHandler):
    calls = 0

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        type(self).calls += 1
        if any(m.get("role") == "tool" for m in body.get("messages", [])):
            delta = {"content": "loopback done"}
            finish = "stop"
        else:
            delta = {"tool_calls": [{"index": 0, "id": "call_1",
                                     "function": {"name": "read",
                                                  "arguments": json.dumps({"path": "note.txt"})}}]}
            finish = "tool_calls"
        payload = (f'data: {json.dumps({"choices": [{"index": 0, "delta": delta, "finish_reason": finish}]})}\n\n'
                   "data: [DONE]\n\n").encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def log_message(self, *_args):
        pass


def loopback_workload(command, directory, env, peak_rss):
    # directory is a per-run workspace; the provider config belongs in the
    # isolated agent dir named by env, never in a directory shared across runs.
    agent_dir = Path(env["PI_CODING_AGENT_DIR"])
    agent_dir.mkdir(parents=True, exist_ok=True)
    LoopbackProvider.calls = 0
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), LoopbackProvider)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        (agent_dir / "models.json").write_text(json.dumps({"providers": {"local": {
            "api": "openai-completions",
            "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
            "apiKey": "fixture",
            "models": [{"id": "fixture"}],
        }}}))
        (directory / "note.txt").write_text("loopback fixture contents\n", encoding="utf-8")
        ms, rss, stdout = timed_run(
            command, ["--mode", "json", "--no-session", "--provider", "local",
                      "--model", "fixture", "Read note.txt and reply"],
            directory, env, None, peak_rss)
        events = [json.loads(line) for line in stdout.splitlines()]
        texts = [e["message"]["content"] for e in events
                 if e.get("type") == "message_end" and e["message"].get("role") == "assistant"]
        reads = [
            e["result"] for e in events
            if e.get("type") == "tool_execution_end" and e.get("toolName") == "read"
            and e.get("isError") is False
        ]
        if (len(reads) != 1 or "loopback fixture contents" not in json.dumps(reads[0])
                or "loopback done" not in json.dumps(texts) or LoopbackProvider.calls != 2):
            raise ValueError(f"Loopback run incomplete for {command}: calls={LoopbackProvider.calls}")
        return ms, rss
    finally:
        server.shutdown()
        server.server_close()
        thread.join()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--peak-rss", action="store_true")
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be positive")
    if args.peak_rss and sys.platform != "darwin" and not sys.platform.startswith("linux"):
        parser.error("--peak-rss requires macOS or Linux")
    commands = [args.reference.resolve(), args.candidate.resolve()]
    for command in commands:
        if not command.is_file():
            parser.error(f"benchmark binary not found: {command}")
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp)
        session, count = large_session(directory)
        # Each invocation gets a fresh workspace and its own copy of the
        # session fixture: opening a session may migrate or checkpoint it,
        # so reference and candidate must never share the measured file.
        def run_resume(command, env, workspace):
            copied = workspace / "large.jsonl"
            shutil.copyfile(session, copied)
            return resume_workload(command, copied, count, workspace, env, args.peak_rss)

        def run_loopback(command, env, workspace):
            return loopback_workload(command, workspace, env, args.peak_rss)

        workloads = [
            ("Large-session resume + get_messages", run_resume),
            ("Loopback agent (read tool + final text)", run_loopback),
        ]
        for label, workload in workloads:
            samples = [[], []]
            memory = [[], []]
            slug = "resume" if "resume" in label else "loopback"
            for run in range(args.runs + 1):
                for index in ([0, 1] if run % 2 == 0 else [1, 0]):
                    profile = directory / f"{slug}-{index}-run{run}"
                    profile.mkdir(parents=True)
                    env = dict(PATH=os.environ["PATH"], HOME=str(profile),
                               PI_CODING_AGENT_DIR=str(profile / "agent"),
                               PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1", NO_COLOR="1",
                               OPENROUTER_API_KEY="fixture")
                    ms, rss = workload(commands[index], env, profile)
                    if run:
                        samples[index].append(ms)
                        if rss is not None:
                            memory[index].append(rss)
            for name, data in zip(["reference", "candidate"], samples):
                print(f"{label}, {name}, raw ms: {[round(v, 2) for v in data]}")
            ref, rust = map(statistics.median, samples)
            print(f"{label} median of {args.runs}: reference {ref:.2f} ms, "
                  f"candidate {rust:.2f} ms ({ref / rust:.1f}x)", flush=True)
            if args.peak_rss:
                for name, data in zip(["reference", "candidate"], memory):
                    print(f"{label}, {name}, raw peak MiB: {[round(v, 2) for v in data]}")
                ref_rss, rust_rss = map(statistics.median, memory)
                print(f"{label} peak RSS median: reference {ref_rss:.2f} MiB, "
                      f"candidate {rust_rss:.2f} MiB", flush=True)


if __name__ == "__main__":
    main()
