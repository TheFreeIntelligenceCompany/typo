#!/usr/bin/env python3
"""Unified release benchmark: official Pi vs the release candidate.

Usage:
  python3 benchmarks/release.py /path/to/pi-v1.0.0 /path/to/pi-port \
      --candidate-revision "$(git rev-parse HEAD)" \
      --json /tmp/pi-release-benchmark.json

Covers, on the same host with the same inputs: startup (--version, RPC
start + get_state), HTML export, large-session resume (20,000 messages,
RPC get_messages), and an end-to-end loopback tool turn (read + reply).
Every workload runs one discarded warmup plus N measured repetitions per
binary in alternating order with an isolated profile per invocation.
Wall time is measured without a wrapper; peak RSS is a separate pass
under /usr/bin/time (macOS/Linux) so the wrapper never inflates timing.

The JSON manifest binds every number to both binary SHA-256 hashes, the
candidate source revision, host facts, raw samples, and spread (median,
mean, sample stdev, min, max, p95). A candidate slower or heavier than
the reference on any median is flagged as a regression; --baseline
compares the candidate against a previous manifest's candidate medians.
Exit codes: 0 = pass, 1 = correctness/provenance failure, 3 = regression
flagged (only with --fail-on-regression).
"""
import argparse
import hashlib
import http.server
import json
import os
from pathlib import Path
import platform
import re
import shutil
import statistics
import struct
import subprocess
import sys
import tempfile
import threading
import time

STAMP = "2026-01-01T00:00:00.000Z"


# --- pure helpers (unit-tested in test_release.py) -------------------------

def sha256_file(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def detect_format(path):
    with open(path, "rb") as handle:
        head = handle.read(64 * 1024)
    if head[:4] in (b"\xfe\xed\xfa\xcf", b"\xcf\xfa\xed\xfe"):
        endian = "<" if head[:4] == b"\xcf\xfa\xed\xfe" else ">"
        cputype = struct.unpack_from(endian + "I", head, 4)[0]
        return "Mach-O", {0x0100000C: "arm64", 0x01000007: "x86_64"}.get(
            cputype, f"cpu-{cputype:#x}")
    if head[:4] == b"\xca\xfe\xba\xbe":
        return "Mach-O fat", "multi-arch"
    if head[:4] == b"\x7fELF":
        machine = struct.unpack_from("<H", head, 18)[0]
        return "ELF", {0xB7: "arm64", 0x3E: "x86_64"}.get(machine, f"machine-{machine}")
    if head[:2] == b"MZ":
        off = struct.unpack_from("<I", head, 0x3C)[0]
        if head[off:off + 4] == b"PE\x00\x00":
            machine = struct.unpack_from("<H", head, off + 4)[0]
            return "PE", {0xAA64: "arm64", 0x8664: "x86_64"}.get(machine, f"machine-{machine:#x}")
        return "PE (unparsed)", "unknown"
    return "unknown", "unknown"


def summarize(samples):
    """Spread for one sample set; p95 is nearest-rank."""
    data = sorted(samples)
    n = len(data)
    median = statistics.median(data)
    mean = statistics.fmean(data)
    stdev = statistics.stdev(data) if n > 1 else 0.0
    return {"n": n, "raw": [round(v, 2) for v in samples], "median": round(median, 2),
            "mean": round(mean, 2), "stdev": round(stdev, 2),
            "min": round(data[0], 2), "max": round(data[-1], 2),
            "p95": round(data[max(0, -(-95 * n // 100) - 1)], 2),
            "cv_pct": round(100 * stdev / mean, 2) if mean else 0.0}


def assess(ref_median, cand_median, baseline_median=None, threshold_pct=10.0):
    """Flag candidate regressions vs the reference and an optional baseline."""
    flags = []
    if ref_median is not None and cand_median > ref_median:
        flags.append(f"candidate median {cand_median} exceeds reference {ref_median}")
    if baseline_median is not None and baseline_median > 0:
        delta = 100 * (cand_median - baseline_median) / baseline_median
        if delta > threshold_pct:
            flags.append(f"candidate median regressed {delta:.1f}% vs baseline {baseline_median}")
    ratio = round(ref_median / cand_median, 2) if ref_median and cand_median else None
    return {"ratio_ref_over_candidate": ratio, "regressions": flags}


# --- fixtures and runners ---------------------------------------------------

def small_fixture(directory):
    rows = [dict(type="session", version=3, id="benchmark", timestamp=STAMP,
                 cwd=str(directory))]
    parent = None
    for i in range(1000):
        entry_id = f"{i:08x}"
        rows.append(dict(type="message", id=entry_id, parentId=parent, timestamp=STAMP,
                         message=dict(role="user", timestamp=1767225600000,
                                      content=[dict(type="text", text=f"Benchmark message {i}")])))
        parent = entry_id
    (directory / "session.jsonl").write_text(
        "".join(json.dumps(r) + "\n" for r in rows), encoding="utf-8")
    return rows


def large_fixture(directory, count=20_000):
    rows = [dict(type="session", version=3, id="extended", timestamp=STAMP,
                 cwd=str(directory))]
    parent = None
    for i in range(count):
        entry_id = f"{i:08x}"
        rows.append(dict(type="message", id=entry_id, parentId=parent, timestamp=STAMP,
                         message=dict(role="user", timestamp=1767225600000,
                                      content=[dict(type="text", text=f"Benchmark message {i}")])))
        parent = entry_id
    path = directory / "large.jsonl"
    path.write_text("".join(json.dumps(r) + "\n" for r in rows), encoding="utf-8")
    return path, count


def run_timed(command, args, directory, env, stdin=None, peak_rss=False, timeout=120):
    invocation = [str(command), *args]
    if peak_rss:
        if sys.platform == "darwin":
            invocation = ["/usr/bin/time", "-l", *invocation]
        else:
            invocation = ["/usr/bin/time", "-f", "pi-benchmark-peak-kib %M", "--", *invocation]
        env = dict(env, LC_ALL="C")
    start = time.perf_counter_ns()
    result = subprocess.run(invocation, cwd=directory, env=env, input=stdin,
                            capture_output=True, timeout=timeout)
    elapsed = (time.perf_counter_ns() - start) / 1e6
    if result.returncode != 0:
        raise RuntimeError(f"{command} {args[0]} exited {result.returncode}: "
                           f"{result.stderr.decode(errors='replace')[:400]}")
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


def base_env(profile):
    profile.mkdir(parents=True, exist_ok=True)
    return dict(PATH=os.environ["PATH"], HOME=str(profile),
                PI_CODING_AGENT_DIR=str(profile / "agent"), PI_OFFLINE="1",
                PI_SKIP_VERSION_CHECK="1", NO_COLOR="1", OPENROUTER_API_KEY="fixture")


class LoopbackProvider(http.server.BaseHTTPRequestHandler):
    calls = 0

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        type(self).calls += 1
        if any(m.get("role") == "tool" for m in body.get("messages", [])):
            delta, finish = {"content": "loopback done"}, "stop"
        else:
            delta = {"tool_calls": [{"index": 0, "id": "call_1", "function": {
                "name": "read", "arguments": json.dumps({"path": "note.txt"})}}]}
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


def make_workloads(shared, session_small, large_src, large_count):
    """Each workload validates its own output, so timing never counts garbage."""
    def version(cmd, ws, env, rss):
        ms, peak, out = run_timed(cmd, ["--version"], ws, env, peak_rss=rss, timeout=30)
        if not re.fullmatch(rb"\d+\.\d+\.\d+[^\s]*", out.strip()):
            raise ValueError(f"Unexpected --version from {cmd}")
        return ms, peak

    def export(cmd, ws, env, rss):
        out_path = ws / "export.html"
        out_path.unlink(missing_ok=True)
        shutil.copyfile(shared / "session.jsonl", ws / "session.jsonl")
        ms, peak, _ = run_timed(cmd, ["--export", "session.jsonl", "export.html"],
                                ws, env, peak_rss=rss, timeout=60)
        match = re.search(rb'<script id="session-data"[^>]*>([^<]+)</script>',
                          out_path.read_bytes())
        if not match:
            raise ValueError(f"Missing transcript in export from {cmd}")
        import base64
        data = json.loads(base64.b64decode(match[1]))
        if [data["header"], *data["entries"]] != session_small or data["leafId"] != session_small[-1]["id"]:
            raise ValueError(f"Exported transcript differs from input for {cmd}")
        return ms, peak

    def rpc_start(cmd, ws, env, rss):
        ms, peak, out = run_timed(
            cmd, ["--mode", "rpc", "--no-session", "--model", "openrouter/openai/gpt-4o-mini"],
            ws, env, stdin=b'{"type":"get_state","id":"benchmark"}\n', peak_rss=rss, timeout=30)
        state = next(r for r in map(json.loads, out.splitlines()) if r.get("id") == "benchmark")
        data = state["data"]
        if (state["type"] != "response" or not state["success"] or data["isStreaming"]
                or data["messageCount"] != 0):
            raise ValueError(f"Unexpected get_state from {cmd}")
        return ms, peak

    def resume(cmd, ws, env, rss):
        copied = ws / "large.jsonl"
        shutil.copyfile(large_src, copied)
        ms, peak, out = run_timed(
            cmd, ["--mode", "rpc", "--session", str(copied),
                  "--model", "openrouter/openai/gpt-4o-mini"], ws, env,
            stdin=b'{"type":"get_state","id":"s"}\n{"type":"get_messages","id":"m"}\n',
            peak_rss=rss)
        replies = {r["id"]: r for r in map(json.loads, out.splitlines())
                   if r.get("type") == "response"}
        if not replies.get("s", {}).get("success"):
            raise ValueError(f"Resume get_state failed from {cmd}")
        messages = replies["m"]["data"]["messages"]
        if (len(messages) != large_count
                or messages[-1]["content"][0]["text"] != f"Benchmark message {large_count - 1}"):
            raise ValueError(f"Resume returned {len(messages)} messages from {cmd}")
        return ms, peak

    def loopback(cmd, ws, env, rss):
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
                "apiKey": "fixture", "models": [{"id": "fixture"}]}}}))
            (ws / "note.txt").write_text("loopback fixture contents\n", encoding="utf-8")
            ms, peak, out = run_timed(
                cmd, ["--mode", "json", "--no-session", "--provider", "local",
                      "--model", "fixture", "Read note.txt and reply"], ws, env, peak_rss=rss)
            events = [json.loads(line) for line in out.splitlines()]
            texts = [e["message"]["content"] for e in events
                     if e.get("type") == "message_end" and e["message"].get("role") == "assistant"]
            reads = [e["result"] for e in events if e.get("type") == "tool_execution_end"
                     and e.get("toolName") == "read" and e.get("isError") is False]
            if (len(reads) != 1 or "loopback fixture contents" not in json.dumps(reads[0])
                    or "loopback done" not in json.dumps(texts) or LoopbackProvider.calls != 2):
                raise ValueError(f"Loopback incomplete for {cmd}: calls={LoopbackProvider.calls}")
            return ms, peak
        finally:
            server.shutdown()
            server.server_close()
            thread.join()

    return [("version", version, "small"), ("html-export", export, "small"),
            ("rpc-startup", rpc_start, "small"), ("large-resume", resume, "heavy"),
            ("loopback-tool-turn", loopback, "heavy")]


def binary_record(path):
    out = subprocess.run([str(path), "--version"], capture_output=True, timeout=15,
                         env=dict(PATH=os.environ.get("PATH", ""), PI_OFFLINE="1",
                                  PI_SKIP_VERSION_CHECK="1", NO_COLOR="1"))
    fmt, arch = detect_format(path)
    return {"path": str(path), "size_bytes": path.stat().st_size,
            "sha256": sha256_file(path), "format": fmt, "arch": arch,
            "version": out.stdout.decode(errors="replace").strip()}


def git(root, *argv):
    result = subprocess.run(["git", "-C", str(root), *argv],
                            capture_output=True, text=True, timeout=15)
    return result.stdout.strip() if result.returncode == 0 else None


def github_verify(root, revision):
    """Best-effort: confirm the revision exists on GitHub. Never pushes."""
    remote = git(root, "remote", "get-url", "origin") or ""
    match = re.search(r"github\.com[:/]([^/]+)/([^/.]+)", remote)
    if not match or not revision:
        return {"checked": False, "detail": "no GitHub origin or revision"}
    repo = f"{match[1]}/{match[2]}"
    try:
        result = subprocess.run(
            ["gh", "api", f"repos/{repo}/commits/{revision}", "--jq", ".sha"],
            capture_output=True, text=True, timeout=30)
        if result.returncode == 0 and result.stdout.strip() == revision:
            return {"checked": True, "found": True, "repo": repo,
                    "detail": f"gh api repos/{repo}/commits/{revision}"}
        return {"checked": True, "found": False, "repo": repo,
                "detail": (result.stderr or result.stdout).strip()[:300]}
    except Exception as exc:
        return {"checked": False, "detail": str(exc)[:300]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--runs", type=int, default=11, help="repetitions for small workloads")
    parser.add_argument("--runs-heavy", type=int, default=5, help="repetitions for resume/loopback")
    parser.add_argument("--peak-rss", action="store_true", help="separate /usr/bin/time RSS pass")
    parser.add_argument("--candidate-revision", help="full git SHA that built the candidate")
    parser.add_argument("--source-root", type=Path, default=Path(__file__).resolve().parent.parent)
    parser.add_argument("--baseline", type=Path, help="previous release.py JSON manifest")
    parser.add_argument("--regression-threshold-pct", type=float, default=10.0)
    parser.add_argument("--fail-on-regression", action="store_true")
    parser.add_argument("--require-github", action="store_true")
    parser.add_argument("--json", type=Path, help="write the benchmark manifest JSON here")
    args = parser.parse_args()
    if args.runs < 1 or args.runs_heavy < 1:
        parser.error("repetitions must be positive")
    if args.peak_rss and sys.platform != "darwin" and not sys.platform.startswith("linux"):
        parser.error("--peak-rss requires macOS or Linux")
    commands = [args.reference.resolve(), args.candidate.resolve()]
    for command in commands:
        if not command.is_file():
            parser.error(f"benchmark binary not found: {command}")

    root = args.source_root.resolve()
    head = git(root, "rev-parse", "HEAD")
    revision = args.candidate_revision or head
    resolved = git(root, "rev-parse", "--verify", f"{revision}^{{commit}}") if revision else None
    github = github_verify(root, resolved) if resolved else {"checked": False, "detail": "no revision"}
    baseline = {}
    if args.baseline:
        prior = json.loads(args.baseline.read_text(encoding="utf-8"))
        baseline = {w["name"]: w["candidate"]["wall_ms"]["median"]
                    for w in prior.get("workloads", []) if "candidate" in w}

    manifest = {"schema": 1, "host": {"platform": sys.platform, "machine": platform.machine(),
                                      "python": platform.python_version()},
                "artifacts": {"reference": binary_record(commands[0]),
                              "candidate": binary_record(commands[1])},
                "provenance": {"head": head, "candidate_revision": resolved,
                               "working_tree_dirty": bool(git(root, "status", "--porcelain")),
                               "github": github},
                "workloads": [], "failures": []}
    any_regression = False
    with tempfile.TemporaryDirectory() as tmp:
        shared = Path(tmp)
        session_small = small_fixture(shared)
        large_src, large_count = large_fixture(shared)
        workloads = make_workloads(shared, session_small, large_src, large_count)
        for name, fn, kind in workloads:
            runs = args.runs if kind == "small" else args.runs_heavy
            entry = {"name": name, "repetitions": runs}
            try:
                for label, samples_wall, samples_rss in (
                        ("wall", True, False), ("rss", False, True)):
                    if label == "rss" and not args.peak_rss:
                        continue
                    wall, rss = [[], []], [[], []]
                    for run in range(runs + 1):
                        for index in ([0, 1] if run % 2 == 0 else [1, 0]):
                            ws = shared / f"{name}-{label}-{index}-{run}"
                            ws.mkdir(parents=True, exist_ok=True)
                            ms, peak = fn(commands[index], ws, base_env(ws / "profile"),
                                          rss=(label == "rss"))
                            if run:
                                (wall if label == "wall" else rss)[index].append(
                                    ms if label == "wall" else peak)
                    ref_s = summarize((wall if label == "wall" else rss)[0])
                    cand_s = summarize((wall if label == "wall" else rss)[1])
                    verdict = assess(ref_s["median"], cand_s["median"],
                                     baseline.get(name) if label == "wall" else None,
                                     args.regression_threshold_pct)
                    any_regression = any_regression or bool(verdict["regressions"])
                    key = "wall_ms" if label == "wall" else "peak_rss_mib"
                    entry.setdefault("reference", {})[key] = ref_s
                    entry.setdefault("candidate", {})[key] = cand_s
                    entry[f"{key}_assessment"] = verdict
                    print(f"{name} {key}: reference median {ref_s['median']} "
                          f"(min {ref_s['min']}, max {ref_s['max']}, stdev {ref_s['stdev']}), "
                          f"candidate median {cand_s['median']} "
                          f"(min {cand_s['min']}, max {cand_s['max']}, stdev {cand_s['stdev']}), "
                          f"ratio {verdict['ratio_ref_over_candidate']}x", flush=True)
                    for flag in verdict["regressions"]:
                        print(f"REGRESSION {name} {key}: {flag}", flush=True)
            except Exception as exc:
                entry["error"] = str(exc)[:500]
                manifest["failures"].append(f"{name}: {exc}")
                print(f"FAIL {name}: {exc}", flush=True)
            manifest["workloads"].append(entry)

    for label in ("reference", "candidate"):
        a = manifest["artifacts"][label]
        print(f"{label}: {a['format']} {a['arch']} {a['size_bytes']} bytes "
              f"sha256={a['sha256']} version={a['version']}")
    print(f"provenance: head={head} candidate_revision={resolved} "
          f"github_checked={github.get('checked')} github_found={github.get('found')}")
    if args.json:
        args.json.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
        print(f"manifest: {args.json}")
    if manifest["failures"]:
        return 1
    if args.require_github and not github.get("found"):
        return 1
    if any_regression and args.fail_on_regression:
        return 3
    print("release benchmark: PASS" + (" (regressions flagged)" if any_regression else ""))
    return 0


if __name__ == "__main__":
    sys.exit(main())
