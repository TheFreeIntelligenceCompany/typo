"""PTY differential for B18 terminal/process signals: Pi 1.0.0 vs Rust port.

Usage: python3 tests/reference/terminal-signals.py /path/to/pi /path/to/pi-port

Scenarios per binary, each in a fresh PTY + isolated agent dir:
  idle-term / idle-hup  SIGTERM/SIGHUP at the idle editor: exit code, session_shutdown
                        hook marker, alt-screen leave, raw-mode (termios) restoration.
  shell-term            SIGTERM during `!sleep`: process exits, sleep child reaped.
  shell-ctrlc           Ctrl+C byte during `!sleep`: (cancelled), prompt returns,
                        sleep child reaped, then double Ctrl+C exits.
  resize-paste          bracketed paste marker + winsize resize keep the editor alive.
Exit 0 only when both binaries agree on the compared observables.
"""
import fcntl
import json
import os
import pathlib
import pty
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time


# The developer's own credentials and settings must not reach this script.
# `TYPO_AGENT_DIR` outranks `PI_CODING_AGENT_DIR` (`resources::agent_dir`) and `TYPO_OFFLINE` is
# honoured beside `PI_OFFLINE` (`resources::offline`), so both are dropped rather than pinned.
# Names are matched by shape, not listed: thirty key-shaped variables exist today. Tracked in #140.
def _inherited():
    return {k: v for k, v in os.environ.items()
            if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                "_CREDENTIALS", "_BASE_URL"))
                    or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                     "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                    or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))}

EXT = """import {writeFileSync} from "node:fs";
export default pi => pi.on("session_shutdown", e => writeFileSync(process.env.SHUTDOWN_MARKER, e.reason));
"""


def read_available(master, pending, timeout=0.2):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if not select.select([master], [], [], max(0, deadline - time.monotonic()))[0]:
            break
        try:
            chunk = os.read(master, 16384)
        except OSError:
            break
        if not chunk:
            break
        pending.extend(chunk)
    return pending


def wait_idle(master, pending, proc, timeout=20):
    deadline = time.monotonic() + timeout
    last = -1
    stable = 0
    while time.monotonic() < deadline:
        read_available(master, pending, 0.3)
        if len(pending) == last:
            stable += 1
            if stable >= 3 and len(pending) > 0:
                return pending
        else:
            stable = 0
        last = len(pending)
        assert proc.poll() is None, ("exited during startup", bytes(pending[-2000:]))
    raise AssertionError(("startup never idled", bytes(pending[-2000:])))


def sleeper_command(root):
    name = "pi-sleeper-" + root.name
    (root / name).symlink_to("/bin/sleep")
    return "./" + name + " 47"


def sleep_pids(token):
    out = subprocess.run(["pgrep", "-f", token], capture_output=True, text=True).stdout.split()
    return [p for p in out if int(p) != os.getpid()]


def start(binary, root):
    (root / "ext.mjs").write_text(EXT)
    env = dict(_inherited(), HOME=str(root), PI_CODING_AGENT_DIR=str(root),
               SHUTDOWN_MARKER=str(root / "closed"), PI_OFFLINE="1")
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
    original = termios.tcgetattr(slave)
    proc = subprocess.Popen([binary, "--no-session", "-e", str(root / "ext.mjs")],
                            env=env, cwd=str(root), stdin=slave, stdout=slave, stderr=slave)
    pending = bytearray()
    wait_idle(master, pending, proc)
    return proc, master, slave, original, pending


def finish(proc, master, slave, original, pending):
    read_available(master, pending, 0.3)
    code = proc.wait(timeout=5)
    restored = termios.tcgetattr(slave)
    strip = lambda t: [t[0], t[1], t[2], t[3] & ~getattr(termios, "PENDIN", 0), t[4], t[5], t[6]]
    return {
        "exit": code,
        "leave_alt_screen": b"\x1b[?1049l" in pending,
        "bracketed_paste_off": b"\x1b[?2004l" in pending,
        "termios_restored": strip(restored) == strip(original),
        "tail": bytes(pending[-300:]),
    }


def run(binary):
    results = {}
    for name, sig in [("idle-term", signal.SIGTERM), ("idle-hup", signal.SIGHUP)]:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            proc, master, slave, original, pending = start(binary, root)
            try:
                proc.send_signal(sig)
                result = finish(proc, master, slave, original, pending)
                marker = root / "closed"
                result["shutdown_marker"] = marker.read_text() if marker.exists() else None
                results[name] = result
            finally:
                if proc.poll() is None:
                    proc.kill(); proc.wait()
                os.close(master); os.close(slave)
    # shell child termination, via SIGTERM and via Ctrl+C byte
    for name, interrupt in [("shell-term", None), ("shell-ctrlc", b"\x03")]:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            proc, master, slave, original, pending = start(binary, root)
            token = sleeper_command(root)
            try:
                os.write(master, ("!" + token + "\r").encode())
                deadline = time.monotonic() + 10
                while not sleep_pids(token):
                    assert time.monotonic() < deadline, ("sleep never started", bytes(pending[-1000:]))
                    read_available(master, pending, 0.2)
                if interrupt is None:
                    proc.send_signal(signal.SIGTERM)
                    result = finish(proc, master, slave, original, pending)
                else:
                    os.write(master, interrupt)
                    read_available(master, pending, 0.4)
                    still_running = bool(sleep_pids(token))
                    if still_running:
                        os.write(master, b"\x1b")
                    deadline = time.monotonic() + 10
                    while sleep_pids(token):
                        assert time.monotonic() < deadline, "shell child still running after Escape"
                        read_available(master, pending, 0.2)
                    wait_idle(master, pending, proc)

                    os.write(master, b"\x03\x03")
                    result = finish(proc, master, slave, original, pending)
                    result["running_after_ctrl_c"] = still_running
                time.sleep(0.3)
                result["sleep_reaped"] = sleep_pids(token) == []
                marker = root / "closed"
                result["shutdown_marker"] = marker.read_text() if marker.exists() else None
                results[name] = result
            finally:
                if proc.poll() is None:
                    proc.kill(); proc.wait()
                for pid in sleep_pids(token):
                    try: os.kill(int(pid), signal.SIGKILL)
                    except ProcessLookupError: pass
                os.close(master); os.close(slave)
    # resize + paste stay in the editor
    with tempfile.TemporaryDirectory() as tmp:
        root = pathlib.Path(tmp)
        proc, master, slave, original, pending = start(binary, root)
        try:
            pasted = "original " * 200
            os.write(master, b"\x1b[200~" + pasted.encode() + b"\x1b[201~")
            wait_idle(master, pending, proc, timeout=10)
            fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 10, 30, 0, 0))
            wait_idle(master, pending, proc, timeout=10)
            results["resize-paste"] = {
                "alive_after": proc.poll() is None,
                "paste_marker": b"[paste #" in pending,
            }
            os.write(master, b"\x03\x03")
            result = finish(proc, master, slave, original, pending)
            results["resize-paste"].update(result)
            marker = root / "closed"
            results["resize-paste"]["shutdown_marker"] = marker.read_text() if marker.exists() else None
        finally:
            if proc.poll() is None:
                proc.kill(); proc.wait()
            os.close(master); os.close(slave)
    return results


def main():
    pi, rust = sys.argv[1], sys.argv[2]
    report = {}
    for label, binary in [("pi", pi), ("rust", rust)]:
        report[label] = run(binary)
        print(f"== {label} ({binary})")
        for name, r in report[label].items():
            shown = {k: v for k, v in r.items() if k != "tail"}
            print(f"  {name}: {json.dumps(shown, default=str)}")
    compared = ["exit", "shutdown_marker", "leave_alt_screen", "bracketed_paste_off", "termios_restored", "sleep_reaped", "running_after_ctrl_c", "alive_after", "paste_marker"]
    failures = []
    for name in report["pi"]:
        for key in compared:
            a, b = report["pi"][name].get(key), report["rust"][name].get(key)
            if a != b:
                failures.append(f"{name}.{key}: pi={a!r} rust={b!r}")
    if failures:
        print("MISMATCHES:")
        for failure in failures:
            print(" ", failure)
        return 1
    print("terminal signal observables match")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
