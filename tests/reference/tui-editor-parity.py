#!/usr/bin/env python3
"""Deterministic PTY differential: Pi 1.0.0 vs Rust port editor semantics.

Usage: python3 tests/reference/tui-editor-parity.py /path/to/pi /path/to/pi-port

Why this exists: packages/tui/test/editor.test.ts (194 cases in the pinned
tree) tests the TypeScript Editor class in-process. The observable equivalent
for both executables is the prompt text the editor hands to the agent on
submit. This script makes that observable without any provider or network:
a capture extension registers an `input` handler that records `event.text`
to a file and returns `{action:"handled"}`, so no model is ever called and
no credential is used. Both binaries are driven through a real PTY at
80x24 in fullscreen and regular mode with the identical key batteries.

Each battery case also carries the expected text derived from the pinned
upstream editor tests (and the Rust PTY battery in tests/fixtures/editor.py,
which encodes the same expectations for the Rust binary alone), so the run
fails if the two binaries agree with each other but not with upstream.

Evidence class: TRUE-PTY. Requires a host with free PTY devices; sandboxes
that deny `pty.openpty()` cannot run it (recorded in
docs/upstream-tui-extension-parity.md).
"""
import json
import os
import pty
import select
import struct
import fcntl
import subprocess
import sys
import tempfile
import termios
import time
from pathlib import Path

EXT = r"""
import fs from "node:fs";
export default pi => {
  pi.on("session_start", () => fs.writeFileSync("ready", "1"));
  pi.on("input", (event) => {
    fs.appendFileSync("captured", JSON.stringify(event.text) + "\n");
    return {action: "handled"};
  });
};
"""

# (key bytes sent to the PTY, expected captured text, upstream anchor)
CASES = [
    (b"hello world\r", "hello world", "plain typing / submit"),
    ("héllo δ world\r".encode(), "héllo δ world",
     "editor.test.ts: Unicode text editing behavior"),
    (b"foo bar baz\x17!\r", "foo bar !",
     "editor.test.ts: deletes words correctly with Ctrl+W (foo bar )"),
    (b"foo bar baz\x17\x01\x19\x05Z\r", "bazfoo bar Z",
     "editor.test.ts: Ctrl+W saves to kill ring and Ctrl+Y yanks it"),
    (b"first\\\rsecond\r", "first\nsecond",
     "editor.test.ts: Backslash+Enter newline workaround"),
    (b"abc\x01X\x05Y\r", "XabcY",
     "editor.test.ts: Ctrl+A / Ctrl+E line start/end"),
    (b"one three\x1b[1;5Dtwo \x05\r", "one two three",
     "editor.test.ts: Ctrl+Left/Right word navigation"),
    (b"prefix \x1b[200~multi\nline\x1b[201~\r", "prefix multi\nline",
     "editor.test.ts: bracketed paste / Paste marker atomic behavior"),
    ("\U0001f469\U0001f3fd\u200d\U0001f52cZ\x02\x7f\r".encode(), "Z",
     "editor.test.ts: grapheme Backspace over multi-code-unit emoji"),
    (b"one two three\x1f!\r", "one two!",
     "editor.test.ts: Undo coalesces word characters"),
]


def run_one(exe, mode):
    with tempfile.TemporaryDirectory(prefix="tui-editor-parity-") as tmp:
        root = Path(tmp)
        (root / "capture.mjs").write_text(EXT)
        env = dict(os.environ, HOME=tmp, PI_CODING_AGENT_DIR=tmp,
                   PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1",
                   TERM="xterm-256color")
        for key in list(env):
            if key.endswith("_API_KEY") or key.endswith("_AUTH_TOKEN"):
                del env[key]
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ,
                    struct.pack("HHHH", 24, 80, 0, 0))
        proc = subprocess.Popen(
            [exe, "--offline", "--no-session", "--tui-mode", mode,
             "-e", str(root / "capture.mjs")],
            cwd=root, env=env, stdin=slave, stdout=slave, stderr=slave)
        os.close(slave)
        screen = bytearray()

        def captured():
            path = root / "captured"
            if not path.exists():
                return []
            return [json.loads(line) for line in
                    path.read_text().splitlines() if line.strip()]

        def pump(timeout=0.1):
            if select.select([master], [], [], timeout)[0]:
                try:
                    screen.extend(os.read(master, 65536))
                except OSError:
                    pass

        def wait_for(pred, what, timeout=30):
            deadline = time.monotonic() + timeout
            while not pred():
                if time.monotonic() > deadline or proc.poll() is not None:
                    raise AssertionError(
                        f"{exe} mode={mode} waiting for {what}: "
                        f"exit={proc.poll()} captured={captured()} "
                        f"screen_tail={bytes(screen[-1500:])!r}")
                pump(0.05)

        try:
            wait_for(lambda: (root / "ready").exists(), "session_start")
            wait_for(lambda: screen and not (termios.tcgetattr(master)[3] & termios.ICANON),
                     "editor in raw mode")
            results = []
            for index, (keys, expected, _anchor) in enumerate(CASES, 1):
                os.write(master, keys)
                wait_for(lambda n=index: len(captured()) >= n,
                         f"capture {index}")
                results.append(captured()[-1])
            # History: Up recalls the last submitted prompt at its start; typing "X"
            # and submitting prefixes the recalled prompt.
            os.write(master, b"\x1b[AX\r")
            wait_for(lambda: len(captured()) >= len(CASES) + 1, "history")
            history = captured()[-1]
            # Quit with Ctrl+D at an empty prompt.
            os.write(master, b"\x04")
            deadline = time.monotonic() + 10
            while proc.poll() is None and time.monotonic() < deadline:
                pump(0.05)
            code = proc.poll()
            return results, history, code
        finally:
            if proc.poll() is None:
                proc.kill()
            proc.wait()
            os.close(master)


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    pi, rust = map(os.path.abspath, sys.argv[1:])
    failures = []
    for mode in ("fullscreen", "regular"):
        outcomes = {}
        for label, exe in (("pi", pi), ("rust", rust)):
            try:
                outcomes[label] = run_one(exe, mode)
            except Exception as error:  # report, then compare what we have
                failures.append(f"[{mode}/{label}] run failed: {error}")
                outcomes[label] = None
            else:
                results, history, code = outcomes[label]
                for (keys, expected, anchor), got in zip(CASES, results):
                    status = "OK " if got == expected else "MISMATCH"
                    print(f"[{mode}/{label}] {status} keys={keys!r} "
                          f"expected={expected!r} got={got!r} ({anchor})")
                    if got != expected:
                        failures.append(
                            f"[{mode}/{label}] upstream expectation: "
                            f"keys={keys!r} expected={expected!r} got={got!r}")
                want_history = "X" + CASES[-1][1]
                status = "OK " if history == want_history else "MISMATCH"
                print(f"[{mode}/{label}] {status} history: "
                      f"expected={want_history!r} got={history!r}")
                if history != want_history:
                    failures.append(f"[{mode}/{label}] history: "
                                    f"expected={want_history!r} got={history!r}")
                if code != 0:
                    failures.append(f"[{mode}/{label}] exit code {code}")
        if outcomes.get("pi") and outcomes.get("rust"):
            if outcomes["pi"] != outcomes["rust"]:
                failures.append(
                    f"[{mode}] binaries differ: pi={outcomes['pi']!r} "
                    f"rust={outcomes['rust']!r}")
            else:
                print(f"[{mode}] pi == rust (captures, history, exit)")
    if failures:
        print("FAILURES:")
        for failure in failures:
            print(" -", failure)
        sys.exit(1)
    print("ALL TUI EDITOR PARITY CASES MATCH")


if __name__ == "__main__":
    main()
