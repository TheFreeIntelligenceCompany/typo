#!/usr/bin/env python3
"""Startup time, memory and size next to the Rust version, against the budgets in DESIGN.md.

  bench.py ASSEMBLY_EXECUTABLE RUST_EXECUTABLE

Times are wall clock from posix_spawn to the end of the process, both programs taking
turns. A part that is not written yet is reported as such and never timed. A whole turn is
measured when TYPO_LLAMA_SERVER and TYPO_MODEL are set as for the tests (tests/turns.py);
its time is mostly the model's.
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
TURNS = 40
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


def whole_turns(programs, root):
    """{name: (median ms, KiB of the largest process)} of `-p` with a published model on a real
    llama-server. Both programs work in the same folder, so that their requests are the same."""
    sys.dont_write_bytecode = True
    sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "../tests"))
    import support
    import turns
    try:
        url = turns.server()
    except support.Skip as reason:
        print(f"no whole turn: {reason}")
        return None
    os.makedirs(f"{root}/project")
    for name in programs:
        os.makedirs(f"{root}/{name}-turn/.typo/agent")
        with open(f"{root}/{name}-turn/.typo/agent/models.json", "w") as file:
            json.dump({"providers": {"local": {"baseUrl": url + "/v1", "apiKey": turns.KEY, "api": "openai-completions",
                                               "models": [{"id": "small", "contextWindow": 60000, "maxTokens": 2000}]}}}, file)

    def turn(name, watch=None):
        env = {"HOME": f"{root}/{name}-turn", "PATH": os.environ["PATH"]}
        started = time.perf_counter()
        process = subprocess.Popen([programs[name], "-p", "-ns", "--no-session", turns.HELLO], stdin=subprocess.DEVNULL,
                                   stdout=subprocess.PIPE, env=env, cwd=f"{root}/project")
        result = watch(process) if watch else None
        text = process.communicate()[0]
        assert process.returncode == 0 and text.strip(), (name, process.returncode, text)
        return result or (time.perf_counter() - started) * 1000

    times, sizes = {name: [] for name in programs}, {}
    for number in range(TURNS + 1):         # the first of each fills the caches and is not counted
        for name in programs:
            elapsed = turn(name)
            if number:
                times[name].append(elapsed)
    for name in programs:
        sizes[name] = max(turn(name, largest) for _ in range(5))
    return {name: (statistics.median(times[name]), sizes[name]) for name in programs}


def largest(process):
    """The highest resident KiB of a process or one it started, read until it ends."""
    most = 0
    while process.poll() is None:
        waiting = [process.pid]
        while waiting:
            pid = waiting.pop()
            try:
                with open(f"/proc/{pid}/task/{pid}/children") as file:
                    waiting += file.read().split()
                with open(f"/proc/{pid}/status") as file:
                    most = max([most] + [int(line.split()[1]) for line in file if line.startswith("VmHWM:")])
            except (FileNotFoundError, ProcessLookupError):
                pass
        time.sleep(0.002)
    return most


def answered(done):
    for line in done.stdout.splitlines():
        if line.startswith(b"{") and json.loads(line).get("command") == "get_state":
            return done.returncode == 0
    return False


def main():
    programs = {"assembly": os.path.abspath(sys.argv[1]), "Rust": os.path.abspath(sys.argv[2])}
    if not os.path.exists(programs["Rust"]):
        print(f"No Rust executable at {programs.pop('Rust')}; measuring the assembly one only.")
    with tempfile.TemporaryDirectory() as root:
        homes = {}
        for name in programs:
            os.mkdir(f"{root}/{name}")
            homes[name] = {"HOME": f"{root}/{name}", "PATH": os.environ["PATH"]}
        spawn = [once("/bin/true", [], homes["assembly"])[0] for _ in range(RUNS)]
        print(f"{'':26}{'assembly':>12}{'Rust':>12}   budget")
        print(f"{'/bin/true, ms':26}{statistics.median(spawn):12.3f}{'':12}   (dynamically linked; for scale)")
        cases = [("--version, ms", ["--version"], b"", 1.0, lambda d: d.returncode == 0 and d.stdout),
                 ("--help, ms", ["--help"], b"", None, lambda d: d.returncode == 0 and d.stdout),
                 ("RPC get_state + exit, ms", RPC, b'{"type":"get_state"}\n', 2.0, answered)]
        for label, arguments, text, budget, check in cases:
            times = series(programs, arguments, homes, text, check)
            row(label, {n: t and statistics.median(t) for n, t in times.items()}, budget, "12.3f")
        row("idle RPC resident, KiB", {n: idle_memory(p, homes[n]) for n, p in programs.items()}, 1024, "12d")
        turn = whole_turns(programs, root)
        if turn:
            row("-p, a whole turn, ms", {n: t[0] for n, t in turn.items()}, None, "12.1f")
            row("its largest process, KiB", {n: t[1] for n, t in turn.items()}, None, "12d")
        row("file size, bytes", {n: os.path.getsize(p) for n, p in programs.items()}, None, "12d")


def row(label, values, budget, form):
    cells = "".join(f"{'-':>12}" if n not in values else f"{'not written':>12}" if values[n] is None else format(values[n], form)
                    for n in ("assembly", "Rust"))
    mine = values["assembly"]
    verdict = "" if budget is None else f"{budget:g}: " + ("not measured" if mine is None else "met" if mine < budget else "MISSED")
    print(f"{label:26}{cells}   {verdict}")


main()
