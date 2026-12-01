#!/usr/bin/env python3
"""Measure Typo, Pi and OpenCode release binaries side by side on this machine.

Usage: benchmark.py CONFIG.json OUT.json

CONFIG maps each tool to {"version", "binary", "download_bytes"}. No model is
called. Each process gets a private empty HOME and no API keys.
"""
import json, os, platform, queue, shutil, statistics, subprocess, sys, tempfile, threading, time

CONFIG = json.load(open(sys.argv[1]))
PATH = ":".join(dict.fromkeys(["/usr/bin", "/bin", os.path.dirname(shutil.which("node") or "/usr/bin/node")]))
HEADLESS = {
    "typo": ["--mode", "rpc", "--offline", "--no-session"],
    "pi": ["--mode", "rpc", "--offline", "--no-session"],
    "opencode": ["serve", "--port", "0"],
}


def environment(home):
    return {"HOME": home, "PATH": PATH, "TMPDIR": os.environ.get("TMPDIR", "/tmp"), "PI_OFFLINE": "1",
            "OPENCODE_DISABLE_AUTOUPDATE": "1", "OPENCODE_DISABLE_MODELS_FETCH": "1"}


def tree_rss_mib(roots):
    """Resident memory of each root process and its descendants, and the process count."""
    table = [line.split() for line in subprocess.check_output(["ps", "-axo", "pid=,ppid=,rss="], text=True).splitlines()]
    children = {}
    for pid, parent, _ in table:
        children.setdefault(int(parent), []).append(int(pid))
    rss = {int(pid): int(size) for pid, _, size in table}
    seen, stack = set(), list(roots)
    while stack:
        pid = stack.pop()
        if pid not in seen and pid in rss:
            seen.add(pid)
            stack += children.get(pid, [])
    return sum(rss[p] for p in seen) / 1024, len(seen)


class Agent:
    """One headless process that has confirmed it can take requests."""

    def __init__(self, tool, home):
        os.makedirs(home, exist_ok=True)
        self.tool = tool
        self.process = subprocess.Popen([CONFIG[tool]["binary"], *HEADLESS[tool]], cwd=home, env=environment(home),
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                        text=True, start_new_session=True)
        self.lines = queue.Queue()
        threading.Thread(target=lambda: [self.lines.put(l) for l in self.process.stdout], daemon=True).start()
        if tool != "opencode":
            self.process.stdin.write('{"id":"ready","type":"get_state"}\n')
            self.process.stdin.flush()

    def wait(self, deadline):
        marker = "listening" if self.tool == "opencode" else '"get_state"'
        seen = []
        while time.time() < deadline:
            try:
                line = self.lines.get(timeout=0.2)
            except queue.Empty:
                if self.process.poll() is not None:
                    break
                continue
            seen.append(line)
            if marker in line:
                return
        raise SystemExit(f"{self.tool} did not become ready: {''.join(seen)[-600:]}")

    def close(self):
        try:
            os.killpg(self.process.pid, 9)
        except ProcessLookupError:
            pass
        self.process.wait()


def fleet(tool, count, base):
    started = time.perf_counter()
    agents = [Agent(tool, os.path.join(base, f"{tool}-{count}-{i}")) for i in range(count)]
    try:
        deadline = time.time() + 180
        for agent in agents:
            agent.wait(deadline)
        ready = time.perf_counter() - started
        time.sleep(3)
        memory, processes = tree_rss_mib([a.process.pid for a in agents])
        return {"agents": count, "ready_seconds": round(ready, 3), "rss_mib": round(memory, 1), "processes": processes}
    finally:
        for agent in agents:
            agent.close()


def main():
    results = {"machine": subprocess.check_output(["sysctl", "-n", "machdep.cpu.brand_string"], text=True).strip(),
               "memory_gib": int(subprocess.check_output(["sysctl", "-n", "hw.memsize"], text=True)) // 2**30,
               "os": f"macOS {platform.mac_ver()[0]}", "date": time.strftime("%Y-%m-%d"), "tools": {}}
    with tempfile.TemporaryDirectory() as base:
        startup = {tool: [] for tool in CONFIG}
        for run in range(23):  # Interleaved so background load hits every tool alike; two warmups.
            for tool, spec in CONFIG.items():
                home = os.path.join(base, f"{tool}-version")
                os.makedirs(home, exist_ok=True)
                t = time.perf_counter()
                subprocess.run([spec["binary"], "--version"], env=environment(home), cwd=home, check=True,
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=60)
                if run >= 2:
                    startup[tool].append((time.perf_counter() - t) * 1000)
        for tool, spec in CONFIG.items():
            singles = [fleet(tool, 1, os.path.join(base, str(i))) for i in range(5)]
            results["tools"][tool] = {
                "version": spec["version"],
                "download_mb": round(spec["download_bytes"] / 1e6, 1),
                "binary_mb": round(os.path.getsize(spec["binary"]) / 1e6, 1),
                "version_ms": round(statistics.median(startup[tool]), 1),
                "ready_ms": round(statistics.median(s["ready_seconds"] for s in singles) * 1000, 1),
                "rss_mib": round(statistics.median(s["rss_mib"] for s in singles), 1),
                "processes": singles[0]["processes"],
            }
            print(tool, results["tools"][tool], flush=True)
        for tool in CONFIG:
            results["tools"][tool]["fleet_20"] = fleet(tool, 20, base)
            print(tool, results["tools"][tool]["fleet_20"], flush=True)
        for count in (100, 300):
            results["tools"]["typo"][f"fleet_{count}"] = fleet("typo", count, base)
            print("typo", results["tools"]["typo"][f"fleet_{count}"], flush=True)
    json.dump(results, open(sys.argv[2], "w"), indent=1)


if __name__ == "__main__":
    main()
