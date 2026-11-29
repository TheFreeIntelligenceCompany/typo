#!/usr/bin/env python3
"""Measure Typo startup and close-out (teardown) latency for ephemeral sandbox workloads.

Usage:
    python3 benchmarks/lifecycle.py [path/to/typo]
"""
import fcntl
import json
import os
import pty
import select
import signal
import statistics
import struct
import subprocess
import sys
import tempfile
import termios
import time
from pathlib import Path

BIN = str(Path(sys.argv[1] if len(sys.argv) > 1 else "target/release/typo").resolve())
RUNS = 20
TUI_RUNS = 10


def summarize(samples_ms):
    s = sorted(samples_ms)
    p95_idx = min(len(s) - 1, max(0, int(len(s) * 0.95) - 1))
    return {
        "n": len(s),
        "min_ms": round(s[0], 2),
        "median_ms": round(statistics.median(s), 2),
        "p95_ms": round(s[p95_idx], 2),
        "max_ms": round(s[-1], 2),
    }


def drain_wait(proc, master, timeout=5.0):
    deadline = time.perf_counter() + timeout
    while proc.poll() is None and time.perf_counter() < deadline:
        if select.select([master], [], [], 0.02)[0]:
            try:
                if not os.read(master, 32768):
                    break
            except OSError:
                break
    return proc.wait(timeout=2.0)


def main():
    base_env = os.environ.copy()
    for k in list(base_env):
        if k.endswith("_API_KEY") or k.startswith("PI_") or k.startswith("TYPO_"):
            del base_env[k]

    results = {}
    with tempfile.TemporaryDirectory() as tmp:
        agent_dir = Path(tmp) / "agent"
        agent_dir.mkdir()
        (agent_dir / "settings.json").write_text(json.dumps({"theme": "obsidian"}))
        env = dict(
            base_env,
            TYPO_AGENT_DIR=str(agent_dir),
            TYPO_SKIP_ONBOARDING="1",
            TERM="xterm-256color",
            COLORTERM="truecolor",
        )

        # Warm binary page cache
        subprocess.run([BIN, "--version"], env=env, capture_output=True, check=True)

        # 1. CLI --version end-to-end (spawn -> stdout -> exit)
        cli_ver = []
        for _ in range(RUNS):
            t0 = time.perf_counter()
            subprocess.run([BIN, "--version"], env=env, capture_output=True, check=True)
            cli_ver.append((time.perf_counter() - t0) * 1000.0)
        results["cli_version_total"] = summarize(cli_ver)

        # 2. Headless RPC worker: startup-to-ready + EOF & SIGTERM close-out
        rpc_start, rpc_eof, rpc_sigterm = [], [], []
        for i in range(RUNS):
            t0 = time.perf_counter()
            p = subprocess.Popen(
                [BIN, "--mode", "rpc", "--no-extensions", "--offline", "--no-session"],
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                env=env,
                cwd=tmp,
            )
            p.stdin.write(b'{"id":"1","type":"get_state"}\n')
            p.stdin.flush()
            line = p.stdout.readline()
            t_ready = time.perf_counter()
            assert b'"success":true' in line, line
            rpc_start.append((t_ready - t0) * 1000.0)
            if i % 2 == 0:
                tc0 = time.perf_counter()
                p.stdin.close()
                rc = p.wait(timeout=5)
                tc1 = time.perf_counter()
                assert rc == 0, rc
                rpc_eof.append((tc1 - tc0) * 1000.0)
            else:
                tc0 = time.perf_counter()
                p.send_signal(signal.SIGTERM)
                p.wait(timeout=5)
                tc1 = time.perf_counter()
                rpc_sigterm.append((tc1 - tc0) * 1000.0)
                p.stdin.close()
            p.stdout.close()
            p.stderr.close()
        results["rpc_startup_to_ready"] = summarize(rpc_start)
        results["rpc_closeout_eof"] = summarize(rpc_eof)
        results["rpc_closeout_sigterm"] = summarize(rpc_sigterm)

        # 3. 10x parallel ephemeral RPC worker burst (sandbox swarm)
        burst_start, burst_close, burst_total = [], [], []
        for _ in range(5):
            t0 = time.perf_counter()
            procs = [
                subprocess.Popen(
                    [BIN, "--mode", "rpc", "--no-extensions", "--offline", "--no-session"],
                    stdin=subprocess.PIPE,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                    env=env,
                    cwd=tmp,
                )
                for _ in range(10)
            ]
            for p in procs:
                p.stdin.write(b'{"id":"1","type":"get_state"}\n')
                p.stdin.flush()
            for p in procs:
                line = p.stdout.readline()
                assert b'"success":true' in line
            t_ready = time.perf_counter()
            for p in procs:
                p.stdin.close()
            for p in procs:
                assert p.wait(timeout=5) == 0
                p.stdout.close()
                p.stderr.close()
            t_done = time.perf_counter()
            burst_start.append((t_ready - t0) * 1000.0)
            burst_close.append((t_done - t_ready) * 1000.0)
            burst_total.append((t_done - t0) * 1000.0)
        results["rpc_10x_parallel_startup"] = summarize(burst_start)
        results["rpc_10x_parallel_closeout"] = summarize(burst_close)
        results["rpc_10x_parallel_total"] = summarize(burst_total)

        # 4. Interactive Fullscreen TUI (with OSC 10/11 reply, like Ghostty/Kitty/iTerm2)
        tui_osc_start, tui_exit_close = [], []
        for _ in range(TUI_RUNS):
            m, s = pty.openpty()
            fcntl.ioctl(s, termios.TIOCSWINSZ, struct.pack("HHHH", 34, 120, 0, 0))
            t0 = time.perf_counter()
            p = subprocess.Popen(
                [BIN, "--no-extensions", "--offline", "--no-session"],
                stdin=s,
                stdout=s,
                stderr=s,
                env=env,
                cwd=tmp,
                preexec_fn=os.setsid,
                close_fds=True,
            )
            os.close(s)
            buf = bytearray()
            rk = r10 = r11 = False
            while b"no-model" not in buf:
                if select.select([m], [], [], 2.0)[0]:
                    ch = os.read(m, 32768)
                    buf.extend(ch)
                    if not rk and b"\x1b[?u" in buf:
                        rk = True
                        os.write(m, b"\x1b[?7u\x1b[?1;2c")
                    if not r10 and b"\x1b]10;?" in buf:
                        r10 = True
                        os.write(m, b"\x1b]10;rgb:ecea/e4e4/e4e4\x1b\\")
                    if not r11 and b"\x1b]11;?" in buf:
                        r11 = True
                        os.write(m, b"\x1b]11;rgb:0000/0000/0000\x1b\\")
            t_ready = time.perf_counter()
            tui_osc_start.append((t_ready - t0) * 1000.0)
            tc0 = time.perf_counter()
            os.write(m, b"/exit\r")
            rc = drain_wait(p, m)
            tc1 = time.perf_counter()
            assert rc == 0, rc
            tui_exit_close.append((tc1 - tc0) * 1000.0)
            os.close(m)
        results["tui_fullscreen_startup_osc"] = summarize(tui_osc_start)
        results["tui_fullscreen_closeout_exit"] = summarize(tui_exit_close)

        # 5. Peak RSS (macOS /usr/bin/time -l)
        if Path("/usr/bin/time").exists():
            t_out = subprocess.run(
                ["/usr/bin/time", "-l", BIN, "--mode", "rpc", "--no-extensions", "--offline", "--no-session"],
                input=b'{"id":"1","type":"get_state"}\n',
                env=env,
                cwd=tmp,
                capture_output=True,
            )
            for line in t_out.stderr.decode(errors="ignore").splitlines():
                if "maximum resident set size" in line:
                    rss_bytes = int(line.strip().split()[0])
                    results["rpc_peak_rss_mib"] = round(rss_bytes / (1024 * 1024), 2)

    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main()
