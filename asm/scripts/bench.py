#!/usr/bin/env python3
"""Startup time, memory and size next to the Rust version, against the budgets in DESIGN.md.

  bench.py ASSEMBLY_EXECUTABLE RUST_EXECUTABLE

Times are wall clock from posix_spawn to the end of the process, both programs taking
turns. A part that is not written yet is reported as such and never timed.
"""
import json
import os
import select
import statistics
import subprocess
import sys
import tempfile
import time

RUNS = 300
RPC = ["--mode", "rpc", "--no-session", "--offline"]


def once(program, arguments, env, text=b""):
    started = time.perf_counter()
    done = subprocess.run([program, *arguments], input=text, capture_output=True, env=env)
    return (time.perf_counter() - started) * 1000, done


def series(programs, arguments, homes, text=b"", check=lambda done: done.returncode == 0):
    """{name: sorted times, or None when the program cannot do it}"""
    times = {name: [] for name in programs}
    for name, program in programs.items():
        if not check(once(program, arguments, homes[name], text)[1]):
            times[name] = None
    for _ in range(RUNS):
        for name, program in programs.items():
            if times[name] is not None:
                elapsed, done = once(program, arguments, homes[name], text)
                assert check(done), done
                times[name].append(elapsed)
    return times


def idle_memory(program, env):
    """Resident KiB of an RPC process that has answered get_state and waits; None if it cannot."""
    process = subprocess.Popen([program, *RPC], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=env)
    try:
        process.stdin.write(b'{"type":"get_state"}\n')
        process.stdin.flush()
        if not select.select([process.stdout], [], [], 10)[0] or b"get_state" not in process.stdout.readline():
            return None
        time.sleep(0.5)
        with open(f"/proc/{process.pid}/status") as file:
            return next(int(line.split()[1]) for line in file if line.startswith("VmRSS:"))
    except BrokenPipeError:
        return None
    finally:
        process.kill()
        process.wait()
        process.stdout.close()
        try:
            process.stdin.close()
        except BrokenPipeError:
            pass


def answered(done):
    for line in done.stdout.splitlines():
        if line.startswith(b"{") and json.loads(line).get("command") == "get_state":
            return done.returncode == 0
    return False


def main():
    programs = {"assembly": sys.argv[1], "Rust": sys.argv[2]}
    if not os.path.exists(programs["Rust"]):
        print(f"No Rust executable at {programs.pop('Rust')}; measuring the assembly one only.")
    with tempfile.TemporaryDirectory() as root:
        homes = {}
        for name in programs:
            os.mkdir(f"{root}/{name}")
            homes[name] = {"HOME": f"{root}/{name}", "PATH": os.environ["PATH"]}
        spawn = [once("/bin/true", [], homes["assembly"])[0] for _ in range(RUNS)]
        print(f"{'':26}{'assembly':>12}{'Rust':>12}   budget")
        print(f"{'measuring overhead, ms':26}{statistics.median(spawn):12.3f}{'':12}   (median of /bin/true, included below)")
        cases = [("--version, ms", ["--version"], b"", 1.0, lambda d: d.returncode == 0 and d.stdout),
                 ("--help, ms", ["--help"], b"", None, lambda d: d.returncode == 0 and d.stdout),
                 ("RPC get_state + exit, ms", RPC, b'{"type":"get_state"}\n', 2.0, answered)]
        for label, arguments, text, budget, check in cases:
            times = series(programs, arguments, homes, text, check)
            row(label, {n: t and statistics.median(t) for n, t in times.items()}, budget, "12.3f")
        row("idle RPC resident, KiB", {n: idle_memory(p, homes[n]) for n, p in programs.items()}, 1024, "12d")
        row("file size, bytes", {n: os.path.getsize(p) for n, p in programs.items()}, None, "12d")


def row(label, values, budget, form):
    cells = "".join(f"{'-':>12}" if n not in values else f"{'not written':>12}" if values[n] is None else format(values[n], form)
                    for n in ("assembly", "Rust"))
    mine = values["assembly"]
    verdict = "" if budget is None else f"{budget:g}: " + ("not measured" if mine is None else "met" if mine < budget else "MISSED")
    print(f"{label:26}{cells}   {verdict}")


main()
