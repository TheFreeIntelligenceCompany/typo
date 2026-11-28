#!/usr/bin/env python3
"""PTY differential: user-bash cancellation around fork/exit, Pi vs Rust port.

Usage: python3 tests/reference/user-bash-cancel.py /path/to/pi /path/to/pi-port

Runs both binaries in regular and fullscreen TUI modes with a real PTY and an
isolated agent directory, then compares:

  held-cancel     `!` command holds a child on a FIFO. The interrupt must kill
                  the shell *and* that child; releasing the FIFO afterwards
                  must not produce `leaked`. PIDs are checked by command line
                  (the unique temp dir) before any signal is sent.
  late-complete   The command touches a sentinel and exits, then the test sends
                  the interrupt. The completed command must be recorded as the
                  successful bashExecution, not as cancelled.

Each case's harness result (the `bashExecution` session entry) is read from an
exported session file, so the comparison does not depend on UI wording. Escape
is the regular-mode interrupt; fullscreen uses the `app.interrupt` keybinding
(ctrl+r) configured in keybindings.json.

Exit 0 only when both binaries agree on every compared observable.
"""
import errno
import fcntl
import json
import os
import pty
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time
from pathlib import Path

EXT = """import {writeFileSync} from "node:fs";
export default pi => pi.on("session_start", () => writeFileSync("ready", "1"));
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
        read_available(master, pending, 0.2)
        if len(pending) == last:
            stable += 1
            if stable >= 3 and len(pending) > 0:
                return pending
        else:
            stable = 0
        last = len(pending)
        assert proc.poll() is None, ("exited", bytes(pending[-2000:]))
    raise AssertionError(("never idled", bytes(pending[-2000:])))


def command_of(pid):
    out = subprocess.run(["ps", "-p", str(pid), "-o", "command="],
                         capture_output=True, text=True).stdout.strip()
    return out


def alive_ours(pid, root):
    # Never signal a process whose command line does not carry this run's
    # unique temporary directory.
    return bool(pid) and str(root) in command_of(pid)


def start(binary, root, mode):
    (root / "ext.mjs").write_text(EXT)
    interrupt = b"\x1b"
    if mode == "fullscreen":
        (root / "keybindings.json").write_text(json.dumps({"app.interrupt": "ctrl+r"}))
        interrupt = b"\x12"
    env = {key: value for key, value in os.environ.items()
           if not key.endswith(("_API_KEY", "_AUTH_TOKEN"))}
    env.update(HOME=str(root), PI_CODING_AGENT_DIR=str(root), PI_OFFLINE="1",
               PI_SKIP_VERSION_CHECK="1", TERM="xterm-256color")
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
    proc = subprocess.Popen(
        [binary, "--offline", "--no-session", "--tui-mode", mode,
         "-e", str(root / "ext.mjs")],
        env=env, cwd=str(root), stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)
    pending = bytearray()
    deadline = time.monotonic() + 30
    while not (root / "ready").exists():
        assert time.monotonic() < deadline, ("session_start never ran", bytes(pending[-1000:]))
        read_available(master, pending, 0.1)
    wait_idle(master, pending, proc)
    return proc, master, pending, interrupt


def export_messages(master, pending, proc, root):
    export = root / "transcript.jsonl"
    os.write(master, f"/export {export}\r".encode())
    deadline = time.monotonic() + 20
    while not export.exists():
        assert time.monotonic() < deadline, ("export missing", bytes(pending[-1000:]))
        read_available(master, pending, 0.1)
    wait_idle(master, pending, proc)
    entries = [json.loads(line) for line in export.read_text().splitlines()]
    return [entry["message"] for entry in entries
            if entry.get("message", {}).get("role") == "bashExecution"]


def case_held(master, pending, proc, root, interrupt):
    fifo = root / "hold"
    leaked = root / "leaked"
    command = (
        "exec 2>/dev/null; printf 'HELD-%s' waiting; "
        f"mkfifo {fifo}; printf '%s' $$ > {root/'parent.pid'}; "
        f"( read -r release < {fifo}; [ \"$release\" = release ] && touch {leaked} ) & "
        f"printf '%s' $! > {root/'child.pid'}; sleep 47; wait")
    os.write(master, ("!" + command + "\r").encode())
    deadline = time.monotonic() + 15
    while not ((root / "child.pid").exists() and (root / "parent.pid").exists()):
        assert time.monotonic() < deadline, ("held child never started", bytes(pending[-1000:]))
        read_available(master, pending, 0.1)
    child = int((root / "child.pid").read_text())
    parent = int((root / "parent.pid").read_text())
    # Identity: both PIDs still carry the unique temp dir in their command line.
    assert alive_ours(child, root) and alive_ours(parent, root), (
        "pid identity", parent, command_of(parent), child, command_of(child))
    os.write(master, interrupt)
    deadline = time.monotonic() + 10
    while (alive_ours(child, root) or alive_ours(parent, root)) and time.monotonic() < deadline:
        read_available(master, pending, 0.1)
    survived = alive_ours(child, root) or alive_ours(parent, root)
    # A surviving child would still hold the read end; release it so a missed
    # group kill becomes visible instead of silently passing.
    try:
        fd = os.open(fifo, os.O_WRONLY | os.O_NONBLOCK)
    except OSError as error:
        assert error.errno == errno.ENXIO, error
    else:
        os.write(fd, b"release\n")
        os.close(fd)
        time.sleep(0.2)
    wait_idle(master, pending, proc)
    return {"survived": survived, "leaked": leaked.exists()}


def case_late(master, pending, proc, root, interrupt):
    sentinel = root / "late-sentinel"
    done = root / "late.done"
    os.write(master, (
        f"!exec 2>/dev/null; sleep 0.002; touch {sentinel}; "
        f"printf '%s' done > {done}\r").encode())
    deadline = time.monotonic() + 15
    while not done.exists():
        assert time.monotonic() < deadline, ("command never finished", bytes(pending[-1000:]))
        read_available(master, pending, 0.1)
    # The command has finished: the sentinel and `done` were written, and the
    # pause lets the shell exit. A late interrupt must leave the completed
    # command alone (upstream gates Escape on isBashRunning).
    time.sleep(0.15)
    os.write(master, interrupt)
    wait_idle(master, pending, proc)
    return {"sentinel": sentinel.exists()}


def run(binary, mode):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        proc, master, pending, interrupt = start(binary, root, mode)
        result = {"ready": True}
        try:
            result["held"] = case_held(master, pending, proc, root, interrupt)
            result["late"] = case_late(master, pending, proc, root, interrupt)
            messages = export_messages(master, pending, proc, root)
            result["messages"] = [
                {"cancelled": message.get("cancelled", False),
                 "exitCode": message.get("exitCode"),
                 "has_output": bool(message.get("output"))}
                for message in messages]
            assert len(messages) == 2, result["messages"]
            os.write(master, b"/quit\r")
            deadline = time.monotonic() + 10
            while proc.poll() is None and time.monotonic() < deadline:
                read_available(master, pending, 0.1)
            assert proc.poll() is not None, (
                "quit did not exit", bytes(pending[-2000:]))
            proc.wait()
            result["exit"] = proc.returncode
            return result
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
            os.close(master)


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    pi, rust = map(os.path.abspath, sys.argv[1:])
    report = {}
    failures = []
    for mode in ("regular", "fullscreen"):
        for label, binary in (("pi", pi), ("rust", rust)):
            try:
                outcome = run(binary, mode)
            except Exception as error:
                failures.append(f"[{mode}/{label}] run failed: {error}")
                continue
            report[(mode, label)] = outcome
            print(f"[{mode}/{label}] {json.dumps(outcome)}")
            held_message, late_message = outcome["messages"]
            if held_message["cancelled"] is not True or held_message["exitCode"] is not None:
                failures.append(f"[{mode}/{label}] held command not cancelled: {held_message}")
            if late_message["cancelled"] or late_message["exitCode"] != 0:
                failures.append(f"[{mode}/{label}] late interrupt changed completed result: {late_message}")
            if outcome["held"]["survived"]:
                failures.append(f"[{mode}/{label}] cancelled shell tree survived")
            if outcome["held"]["leaked"]:
                failures.append(f"[{mode}/{label}] cancelled child ran its side effect")
            if not outcome["late"]["sentinel"]:
                failures.append(f"[{mode}/{label}] completed command did not run its side effect")
            if outcome["exit"] != 0:
                failures.append(f"[{mode}/{label}] exit code {outcome['exit']}")
        if (mode, "pi") in report and (mode, "rust") in report:
            a, b = report[(mode, "pi")], report[(mode, "rust")]
            compared = {key: (a.get(key), b.get(key))
                        for key in ("held", "late", "messages")}
            if a["messages"] != b["messages"] or a["held"] != b["held"] \
                    or a["late"] != b["late"]:
                failures.append(f"[{mode}] binaries differ: pi={a} rust={b}")
            else:
                print(f"[{mode}] pi == rust on {sorted(compared)}")
    if failures:
        print("MISMATCHES:")
        for failure in failures:
            print(" ", failure)
        return 1
    print("user-bash cancellation observables match")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
