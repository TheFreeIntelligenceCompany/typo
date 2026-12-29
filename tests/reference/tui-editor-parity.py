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
import re
import select
import struct
import fcntl
import subprocess
import sys
import tempfile
import termios
import time
import unicodedata
from pathlib import Path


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

EXT = r"""
import fs from "node:fs";
export default pi => {
  pi.on("session_start", () => fs.writeFileSync("ready", "1"));
  pi.registerCommand("draft-probe", {
    handler: (_args, ctx) => {
      const text = "a\r\nb\tc\rd\u0085e";
      ctx.ui.setEditorText(text);
      const afterSet = ctx.ui.getEditorText();
      ctx.ui.pasteToEditor("/p\x01q\u007fr\u0085s");
      fs.writeFileSync("draft-readbacks", JSON.stringify([afterSet, ctx.ui.getEditorText()]));
    },
  });
  pi.on("input", (event) => {
    fs.appendFileSync("captured", JSON.stringify(event.text) + "\n");
    return {action: "handled"};
  });
};
"""

RENDER_CONFIGS = [
    (80, 0),
    (80, 1),
    (80, 2),
    (80, 3),
    (40, 0),
    (13, 0),
    (13, 2),
]

# (key bytes sent to the PTY, expected captured text, upstream anchor)
CASES = [
    ("你好，世界\x1b[1;5DX\r".encode(), "你好，X世界",
     "backward motion stops after fullwidth punctuation"),
    ("ภาษาไทย!\x1b[1;5DX\r".encode(), "ภาษาไทยX!",
     "Thai dictionary words stay separate from trailing punctuation"),
    ("\x1b[200~abc.\ufeff. def\x1b[201~\x1b[1;5D\x1b[1;5DX\r".encode(), "abc.\ufeffX. def",
     "word navigation treats BOM as ECMAScript whitespace"),
    ("\x1b[200~abc...\u0085def\x1b[201~\x1b[1;5D\x1b[1;5DX\r".encode(), "abcX...\u0085def",
     "paste preserves NEL and word navigation treats it as punctuation"),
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
    (b"one\x17two\x17\x19\x1by\r", "one",
     "input.test.ts: Alt+Y cycles the kill ring after Ctrl+Y"),
    (b"\x1b[200~a\x1b[106;5ub\x1b[201~\r", "a\nb",
     "editor paste: CSI-u Ctrl+J inside paste decodes to a newline"),
]


def cell_width(char):
    """Approximate terminal cells for the characters the render oracle uses."""
    if char in ("\u200d", "\u200b"):
        return 0
    if unicodedata.combining(char):
        return 0
    if 0x1F1E6 <= ord(char) <= 0x1F1FF:
        # A lone regional indicator takes two cells. A complete flag pair is
        # one two-cell grapheme; the render oracle uses a lone indicator.
        return 2
    if unicodedata.east_asian_width(char) in ("W", "F"):
        return 2
    if ord(char) >= 0x1F300:
        return 2
    return 1


def draw_cells(text, width, start=0):
    """Render text into a fixed cell row; wide chars leave a continuation cell."""
    row = [" "] * width
    col = start
    for char in text:
        cells = cell_width(char)
        if cells == 0:
            continue
        if col + cells > width:
            break
        row[col] = char
        for offset in range(1, cells):
            row[col + offset] = ""
        col += cells
    return "".join(row)


class Screen:
    """Small VT screen model for the editor rows emitted over a PTY.

    It intentionally covers the control sequences emitted by both TUIs while
    capturing a prompt: cursor movement, erasure, SGR, alternate screen and
    OSC/APC. Styles are discarded; text cells, including wide-character
    continuation cells, are retained.
    """

    def __init__(self, rows, columns):
        self.rows = rows
        self.columns = columns
        self.grid = [[" "] * columns for _ in range(rows)]
        self.row = 0
        self.column = 0
        self.saved = (0, 0)

    def clear(self):
        self.grid = [[" "] * self.columns for _ in range(self.rows)]

    def newline(self):
        if self.row + 1 >= self.rows:
            self.grid.pop(0)
            self.grid.append([" "] * self.columns)
        else:
            self.row += 1

    def put(self, char):
        cells = cell_width(char)
        if cells == 0:
            return
        if self.column + cells > self.columns:
            self.column = 0
            self.newline()
        self.grid[self.row][self.column] = char
        for offset in range(1, cells):
            self.grid[self.row][self.column + offset] = ""
        self.column = min(self.columns, self.column + cells)

    def erase(self, mode):
        if mode == 2:
            for row in self.grid:
                row[:] = [" "] * self.columns
        elif mode == 0:
            self.grid[self.row][self.column:] = [" "] * (self.columns - self.column)
            for row in self.grid[self.row + 1:]:
                row[:] = [" "] * self.columns
        elif mode == 1:
            self.grid[self.row][:self.column + 1] = [" "] * (self.column + 1)
            for row in self.grid[:self.row]:
                row[:] = [" "] * self.columns

    def feed(self, source):
        i = 0
        while i < len(source):
            char = source[i]
            if char == "\x1b":
                if i + 1 >= len(source):
                    break
                kind = source[i + 1]
                if kind == "[":
                    j = i + 2
                    while j < len(source) and not ("@" <= source[j] <= "~"):
                        j += 1
                    if j >= len(source):
                        break
                    self.csi(source[i + 2:j], source[j])
                    i = j + 1
                    continue
                if kind in ("]", "_"):
                    j = i + 2
                    while j < len(source):
                        if source[j] == "\x07":
                            j += 1
                            break
                        if source[j] == "\x1b" and j + 1 < len(source) and source[j + 1] == "\\":
                            j += 2
                            break
                        j += 1
                    i = j
                    continue
                if kind in ("(", ")", "*", "+"):
                    i += 3
                    continue
                if kind == "7":
                    self.saved = (self.row, self.column)
                elif kind == "8":
                    self.row, self.column = self.saved
                i += 2
                continue
            if char == "\r":
                self.column = 0
            elif char == "\n":
                self.newline()
            elif char == "\b":
                self.column = max(0, self.column - 1)
            elif char >= " " and char != "\x7f":
                self.put(char)
            i += 1

    def csi(self, parameters, final):
        private = parameters.startswith("?")
        parameters = parameters.lstrip("?>=<")
        values = [int(value) if value else 0 for value in parameters.split(";")] if parameters else []
        first = values[0] if values else 0
        if final in ("H", "f"):
            self.row = max(0, min(self.rows - 1, (values[0] if values else 1) - 1))
            self.column = max(0, min(self.columns, (values[1] if len(values) > 1 else 1) - 1))
        elif final == "A":
            self.row = max(0, self.row - max(1, first))
        elif final == "B":
            self.row = min(self.rows - 1, self.row + max(1, first))
        elif final == "C":
            self.column = min(self.columns, self.column + max(1, first))
        elif final == "D":
            self.column = max(0, self.column - max(1, first))
        elif final == "G":
            self.column = max(0, min(self.columns, max(1, first) - 1))
        elif final == "d":
            self.row = max(0, min(self.rows - 1, max(1, first) - 1))
        elif final == "J":
            self.erase(first)
        elif final == "K":
            line = self.grid[self.row]
            mode = first
            if mode == 2:
                line[:] = [" "] * self.columns
            elif mode == 0:
                line[self.column:] = [" "] * (self.columns - self.column)
            elif mode == 1:
                line[:self.column + 1] = [" "] * (self.column + 1)
        elif private and final in ("h", "l") and 1049 in values:
            if final == "h":
                self.clear()
                self.row = self.column = 0
        elif final == "s":
            self.saved = (self.row, self.column)
        elif final == "u":
            self.row, self.column = self.saved

    def lines(self):
        return ["".join(row) for row in self.grid]


def run_render(exe, mode, width, padding):
    """Capture the editor block and compare its cells with Pi's geometry."""
    with tempfile.TemporaryDirectory(prefix="tui-editor-render-") as tmp:
        root = Path(tmp)
        (root / "settings.json").write_text(json.dumps({"editorPaddingX": padding}))
        env = dict(_inherited(), HOME=tmp, PI_CODING_AGENT_DIR=tmp,
                   PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1",
                   TERM="xterm-256color")
        for key in list(env):
            if key.endswith("_API_KEY") or key.endswith("_AUTH_TOKEN"):
                del env[key]
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ,
                    struct.pack("HHHH", 24, width, 0, 0))
        proc = subprocess.Popen(
            [exe, "--offline", "--no-session", "--tui-mode", mode],
            cwd=root, env=env, stdin=slave, stdout=slave, stderr=slave)
        os.close(slave)
        output = bytearray()

        def pump(timeout=0.05):
            if select.select([master], [], [], timeout)[0]:
                try:
                    output.extend(os.read(master, 65536))
                except OSError:
                    pass

        def wait_for(pred, what, timeout=30):
            deadline = time.monotonic() + timeout
            while not pred():
                if time.monotonic() > deadline or proc.poll() is not None:
                    raise AssertionError(f"{exe} mode={mode} waiting for {what}")
                pump()

        def settle(timeout=1.0):
            deadline = time.monotonic() + timeout
            last = len(output)
            stable = 0
            while time.monotonic() < deadline:
                pump(0.05)
                if len(output) == last:
                    stable += 1
                    if stable >= 4:
                        break
                else:
                    last = len(output)
                    stable = 0

        def snapshot():
            screen = Screen(24, width)
            screen.feed(bytes(output).decode("utf-8", "replace"))
            return screen.lines()

        try:
            wait_for(lambda: output and not (termios.tcgetattr(master)[3]
                          & (termios.ICANON | termios.ECHO)),
                     "editor raw mode")
            effective = min(padding, (width - 1) // 2)
            content = max(1, width - 2 * effective)
            layout = max(1, content - (1 if effective == 0 else 0))
            letters = "a" * max(1, layout - 1)
            flag = "🇨"
            mark = len(output)
            os.write(master, (letters + flag).encode())
            wait_for(lambda: flag.encode() in output[mark:], "flag render")
            settle()
            lines = snapshot()
            top = next(i for i, line in enumerate(lines)
                       if "a" * min(8, len(letters)) in line)
            bottom = top + 2
            if not (lines[top - 1] == "─" * width and lines[bottom] == "─" * width):
                raise AssertionError(
                    f"{exe} mode={mode} width={width} padding={padding}: "
                    f"border rows missing: {lines[top - 1:bottom + 1]!r}")
            expected = [
                draw_cells(" " * effective + letters, width),
                draw_cells(" " * effective + flag, width),
            ]
            actual = lines[top:bottom]
            if actual != expected:
                raise AssertionError(
                    f"{exe} mode={mode} width={width} padding={padding}: "
                    f"wrapped editor rows differ: expected={expected!r} actual={actual!r}")
            if b"\x1b[7m" not in output[mark:]:
                raise AssertionError(
                    f"{exe} mode={mode} width={width} padding={padding}: "
                    "no reverse-video cursor cell")
            # A full first row is exactly layoutWidth cells; at the end the
            # fake cursor occupies the reserved column (padding 0) or the first
            # right-padding cell (padding > 0).
            os.write(master, b"\x15")
            settle()
            mark = len(output)
            end_text = "a" * layout
            os.write(master, end_text.encode())
            wait_for(lambda: end_text[:min(8, len(end_text))].encode() in output[mark:],
                     "end-of-row render")
            settle()
            lines = snapshot()
            top = next(i for i, line in enumerate(lines)
                       if "a" * min(8, len(end_text)) in line)
            expected_row = draw_cells(" " * effective + end_text, width)
            actual_row = lines[top]
            if actual_row != expected_row:
                raise AssertionError(
                    f"{exe} mode={mode} width={width} padding={padding}: "
                    f"cursor-end row differs: expected={expected_row!r} actual={actual_row!r}")
            if lines[top - 1] != "─" * width or lines[top + 1] != "─" * width:
                raise AssertionError(
                    f"{exe} mode={mode} width={width} padding={padding}: "
                    f"cursor-end borders differ: {lines[top - 1:top + 2]!r}")
            if width == 80 and padding == 0:
                rows = [f"draft row {i:02}" for i in range(1, 11)]
                mark = len(output)
                os.write(master, ("\x1b[200~" + "\n".join(rows) + "\x1b[201~").encode())
                wait_for(lambda: rows[-1].encode() in output[mark:], "multiline draft")
                settle()
                visible = [line.strip() for line in snapshot() if line.strip() in rows]
                assert visible == rows[-7:], (exe, mode, visible)
            return effective
        finally:
            if proc.poll() is None:
                proc.kill()
            proc.wait()
            os.close(master)


def run_one(exe, mode):
    with tempfile.TemporaryDirectory(prefix="tui-editor-parity-") as tmp:
        root = Path(tmp)
        (root / "capture.mjs").write_text(EXT)
        env = dict(_inherited(), HOME=tmp, PI_CODING_AGENT_DIR=tmp,
                   PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1",
                   TERM="xterm-256color")
        for key in list(env):
            if key.endswith("_API_KEY") or key.endswith("_AUTH_TOKEN"):
                del env[key]
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ,
                    struct.pack("HHHH", 24, 80, 0, 0))
        # Keep the slave open so terminal state can be compared after exit
        # (restoration check); the child holds its own inherited copy.
        original_termios = termios.tcgetattr(slave)
        proc = subprocess.Popen(
            [exe, "--offline", "--no-session", "--tui-mode", mode,
             "-e", str(root / "capture.mjs")],
            cwd=root, env=env, stdin=slave, stdout=slave, stderr=slave)
        screen = bytearray()

        def captured():
            path = root / "captured"
            if not path.exists():
                return []
            return [json.loads(line) for line in
                    path.read_text().split("\n") if line]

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
            wait_for(lambda: screen and not (termios.tcgetattr(master)[3]
                          & (termios.ICANON | termios.ECHO)),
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
            # The recalled entry has two lines. After the second Up selects
            # the older entry, Down moves within that entry to its second line.
            os.write(master, b"\x1b[A\x1b[A\x1b[BY\r")
            wait_for(lambda: len(captured()) >= len(CASES) + 2, "history down")
            history_down = captured()[-1]
            os.write(master, b"/draft-probe\r")
            readbacks = root / "draft-readbacks"
            wait_for(readbacks.exists, "extension editor readbacks")
            set_text = "a\nb    c\nd\u0085e"
            pasted_text = set_text + " /pq\x7fr\u0085s"
            observed = json.loads(readbacks.read_text())
            count = len(captured())
            os.write(master, b"!\r")
            wait_for(lambda: len(captured()) > count, "submit extension draft")
            if observed != [set_text, pasted_text] or captured()[-1] != pasted_text + "!":
                raise AssertionError(
                    f"{exe} mode={mode} extension readbacks={observed!r}, submitted={captured()[-1]!r}")
            # Pi reserves one cursor cell on an 80-column terminal. With 78
            # letters, a two-cell flag starts a new row by itself.
            flag = "🇨".encode()
            mark = len(screen)
            os.write(master, b"a" * 78 + flag)
            wait_for(lambda: flag in bytes(screen[mark:]), "flag render")
            pump(0.2)
            rendered = Screen(24, 80)
            rendered.feed(bytes(screen).decode("utf-8", "replace"))
            rendered_wrap = any(line.startswith("🇨") for line in rendered.lines())
            os.write(master, b"\x15")
            pump(0.2)
            # Quit with Ctrl+D at an empty prompt.
            os.write(master, b"\x04")
            deadline = time.monotonic() + 10
            while proc.poll() is None and time.monotonic() < deadline:
                pump(0.05)
            code = proc.poll()
            # Terminal state: termios flags restored, alt-screen entered and
            # left exactly in fullscreen mode.
            restored = termios.tcgetattr(slave)[:4] == original_termios[:4]
            alt_ok = (b"\x1b[?1049h" in screen) == (mode == "fullscreen") and (
                b"\x1b[?1049l" in screen) == (mode == "fullscreen")
            return results, history, history_down, rendered_wrap, restored, alt_ok, code
        finally:
            if proc.poll() is None:
                proc.kill()
            proc.wait()
            os.close(master)
            os.close(slave)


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
                results, history, history_down, rendered_wrap, restored, alt_ok, code = (
                    outcomes[label])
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
                want_down = "a\nYb"
                status = "OK " if history_down == want_down else "MISMATCH"
                print(f"[{mode}/{label}] {status} history-down: "
                      f"expected={want_down!r} got={history_down!r}")
                if history_down != want_down:
                    failures.append(f"[{mode}/{label}] history-down: "
                                    f"expected={want_down!r} got={history_down!r}")
                for name, ok in (("rendered-wrap", rendered_wrap),
                                 ("termios-restored", restored),
                                 ("alt-screen", alt_ok)):
                    print(f"[{mode}/{label}] {'OK ' if ok else 'MISMATCH'} {name}")
                    if not ok:
                        failures.append(f"[{mode}/{label}] {name} check failed")
                if code != 0:
                    failures.append(f"[{mode}/{label}] exit code {code}")
        if outcomes.get("pi") and outcomes.get("rust"):
            if outcomes["pi"] != outcomes["rust"]:
                failures.append(
                    f"[{mode}] binaries differ: pi={outcomes['pi']!r} "
                    f"rust={outcomes['rust']!r}")
            else:
                print(f"[{mode}] pi == rust (captures, history, exit)")
        for width, padding in RENDER_CONFIGS:
            for label, exe in (("pi", pi), ("rust", rust)):
                try:
                    effective = run_render(exe, mode, width, padding)
                except Exception as error:
                    failures.append(
                        f"[{mode}/{label}] render width={width} "
                        f"padding={padding} failed: {error}")
                    print(f"[{mode}/{label}] MISMATCH render width={width} "
                          f"padding={padding}: {error}")
                else:
                    print(f"[{mode}/{label}] OK  render width={width} "
                          f"padding={padding} (effective={effective})")
    if failures:
        print("FAILURES:")
        for failure in failures:
            print(" -", failure)
        sys.exit(1)
    print("ALL TUI EDITOR PARITY CASES MATCH")


if __name__ == "__main__":
    main()
