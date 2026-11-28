#!/usr/bin/env python3
"""Replay pinned TUI Input value assertions through extension input dialogs.

This is supplemental evidence for the native ``ctx.ui.input`` entry point, not
the canonical Input comparison.  The canonical adapter is
``tests/reference/tui-input-sdk.py``, which replays all 36 literal cases against
public ``new Input()`` on both hosts.  Here Pi's dialog wraps Input while the
Rust port uses ``Editor::read_dialog``, so only the 33 value assertions are in
scope.  Each dialog is a fresh production editor, so kill-ring and undo state
never leak between probes.

The three Input.render cases are out of scope for the dialog surface; they are
verified directly by the public Input adapter.  The dialog run is retained to
show that the native entry point did not regress.
"""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import pty
import fcntl
import re
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time

TEXT = "你好世界。你好，世界"
WORD = "hello world"
RIGHT = "\x1b[C"

# (upstream line, exact title, probe label, key bytes before Enter, expected value)
PROBES = [
    # submits value including backslash on Enter
    (7, "submits value including backslash on Enter", "submitted", "hello\\", "hello\\"),
    # inserts backslash as regular character
    (28, "inserts backslash as regular character", "value", "\\x", "\\x"),

    # Ctrl+W saves deleted text to kill ring and Ctrl+Y yanks it
    (104, "Ctrl+W saves deleted text to kill ring and Ctrl+Y yanks it", "after Ctrl+W", "foo bar baz\x05\x17", "foo bar "),
    (104, "Ctrl+W saves deleted text to kill ring and Ctrl+Y yanks it", "after Ctrl+A Ctrl+Y", "foo bar baz\x05\x17\x01\x19", "bazfoo bar "),

    # Ctrl+W preserves ASCII punctuation boundaries
    (120, "Ctrl+W preserves ASCII punctuation boundaries", "dot", "foo.bar\x05\x17", "foo."),
    (120, "Ctrl+W preserves ASCII punctuation boundaries", "colon", "foo:bar\x05\x17", "foo:"),

    # Ctrl+W handles Unicode word boundaries
    (134, "Ctrl+W handles Unicode word boundaries", "delete 世界", TEXT + "\x05\x17", "你好世界。你好，"),
    (134, "Ctrl+W handles Unicode word boundaries", "delete ，", TEXT + "\x05\x17\x17", "你好世界。你好"),
    (134, "Ctrl+W handles Unicode word boundaries", "delete 你好", TEXT + "\x05\x17\x17\x17", "你好世界。"),
    (134, "Ctrl+W handles Unicode word boundaries", "delete 。", TEXT + "\x05\x17\x17\x17\x17", "你好世界"),
    (134, "Ctrl+W handles Unicode word boundaries", "delete second 世界", TEXT + "\x05" + "\x17" * 5, "你好"),
    (134, "Ctrl+W handles Unicode word boundaries", "delete second 你好", TEXT + "\x05" + "\x17" * 6, ""),

    # Ctrl+U saves deleted text to kill ring
    (154, "Ctrl+U saves deleted text to kill ring", "after Ctrl+U", WORD + "\x01" + RIGHT * 6 + "\x15", "world"),
    (154, "Ctrl+U saves deleted text to kill ring", "after Ctrl+Y", WORD + "\x01" + RIGHT * 6 + "\x15\x19", WORD),

    # Ctrl+K saves deleted text to kill ring
    (169, "Ctrl+K saves deleted text to kill ring", "after Ctrl+K", WORD + "\x01\x0b", ""),
    (169, "Ctrl+K saves deleted text to kill ring", "after Ctrl+Y", WORD + "\x01\x0b\x19", WORD),

    # Ctrl+Y does nothing when kill ring is empty
    (182, "Ctrl+Y does nothing when kill ring is empty", "empty ring", "test\x05\x19", "test"),

    # Alt+Y cycles through kill ring after Ctrl+Y
    (191, "Alt+Y cycles through kill ring after Ctrl+Y", "after 3 deletes", "first\x05\x17second\x05\x17third\x05\x17", ""),
    (191, "Alt+Y cycles through kill ring after Ctrl+Y", "after Ctrl+Y", "first\x05\x17second\x05\x17third\x05\x17\x19", "third"),
    (191, "Alt+Y cycles through kill ring after Ctrl+Y", "after Alt+Y 1", "first\x05\x17second\x05\x17third\x05\x17\x19\x1by", "second"),
    (191, "Alt+Y cycles through kill ring after Ctrl+Y", "after Alt+Y 2", "first\x05\x17second\x05\x17third\x05\x17\x19\x1by\x1by", "first"),
    (191, "Alt+Y cycles through kill ring after Ctrl+Y", "after Alt+Y 3", "first\x05\x17second\x05\x17third\x05\x17\x19\x1by\x1by\x1by", "third"),

    # Alt+Y does nothing if not preceded by yank
    (220, "Alt+Y does nothing if not preceded by yank", "after typing x", "test\x05\x17other\x05x", "otherx"),
    (220, "Alt+Y does nothing if not preceded by yank", "after Alt+Y", "test\x05\x17other\x05x\x1by", "otherx"),

    # Alt+Y does nothing if kill ring has one entry
    (237, "Alt+Y does nothing if kill ring has one entry", "after Ctrl+Y", "only\x05\x17\x19", "only"),
    (237, "Alt+Y does nothing if kill ring has one entry", "after Alt+Y", "only\x05\x17\x19\x1by", "only"),

    # consecutive Ctrl+W accumulates into one kill ring entry
    (251, "consecutive Ctrl+W accumulates into one kill ring entry", "after 3 Ctrl+W", "one two three\x05\x17\x17\x17", ""),
    (251, "consecutive Ctrl+W accumulates into one kill ring entry", "after Ctrl+Y", "one two three\x05\x17\x17\x17\x19", "one two three"),

    # non-delete actions break kill accumulation
    (266, "non-delete actions break kill accumulation", "after first Ctrl+W", "foo bar baz\x05\x17", "foo bar "),
    (266, "non-delete actions break kill accumulation", "after typing x", "foo bar baz\x05\x17x", "foo bar x"),
    (266, "non-delete actions break kill accumulation", "after second Ctrl+W", "foo bar baz\x05\x17x\x17", "foo bar "),
    (266, "non-delete actions break kill accumulation", "after Ctrl+Y", "foo bar baz\x05\x17x\x17\x19", "foo bar x"),
    (266, "non-delete actions break kill accumulation", "after Alt+Y", "foo bar baz\x05\x17x\x17\x19\x1by", "foo bar baz"),

    # non-yank actions break Alt+Y chain
    (287, "non-yank actions break Alt+Y chain", "after Ctrl+Y", "first\x05\x17second\x05\x17\x19", "second"),
    (287, "non-yank actions break Alt+Y chain", "after typing x", "first\x05\x17second\x05\x17\x19x", "secondx"),
    (287, "non-yank actions break Alt+Y chain", "after Alt+Y", "first\x05\x17second\x05\x17\x19x\x1by", "secondx"),

    # kill ring rotation persists after cycling
    (308, "kill ring rotation persists after cycling", "after Alt+Y", "first\x05\x17second\x05\x17third\x05\x17\x19\x1by", "second"),
    # Upstream types x then setValue(""); backspacing six times reaches the same
    # empty value with a non-yank last action without adding a kill entry.
    (308, "kill ring rotation persists after cycling", "new yank after break", "first\x05\x17second\x05\x17third\x05\x17\x19\x1by" + "\x7f" * 6 + "\x19", "second"),

    # backward deletions prepend, forward deletions append during accumulation
    (335, "backward deletions prepend, forward deletions append during accumulation", "after Ctrl+K", "prefix|suffix\x01" + RIGHT * 6 + "\x0b", "prefix"),
    (335, "backward deletions prepend, forward deletions append during accumulation", "after Ctrl+Y", "prefix|suffix\x01" + RIGHT * 6 + "\x0b\x19", "prefix|suffix"),

    # Alt+D deletes word forward and saves to kill ring
    (350, "Alt+D deletes word forward and saves to kill ring", "delete hello", "hello world test\x01\x1bd", " world test"),
    (350, "Alt+D deletes word forward and saves to kill ring", "delete world", "hello world test\x01\x1bd\x1bd", " test"),
    (350, "Alt+D deletes word forward and saves to kill ring", "after Ctrl+Y", "hello world test\x01\x1bd\x1bd\x19", "hello world test"),

    # Alt+D preserves ASCII punctuation boundaries
    (367, "Alt+D preserves ASCII punctuation boundaries", "delete foo", "foo.bar baz\x01\x1bd", ".bar baz"),
    (367, "Alt+D preserves ASCII punctuation boundaries", "delete .", "foo.bar baz\x01\x1bd\x1bd", "bar baz"),
    (367, "Alt+D preserves ASCII punctuation boundaries", "delete bar", "foo.bar baz\x01\x1bd\x1bd\x1bd", " baz"),

    # Alt+D handles Unicode word boundaries
    (380, "Alt+D handles Unicode word boundaries", "delete 你好", TEXT + "\x01\x1bd", "世界。你好，世界"),
    (380, "Alt+D handles Unicode word boundaries", "delete 世界", TEXT + "\x01\x1bd\x1bd", "。你好，世界"),
    (380, "Alt+D handles Unicode word boundaries", "delete 。", TEXT + "\x01\x1bd\x1bd\x1bd", "你好，世界"),
    (380, "Alt+D handles Unicode word boundaries", "delete second 你好", TEXT + "\x01\x1bd\x1bd\x1bd\x1bd", "，世界"),
    (380, "Alt+D handles Unicode word boundaries", "delete ，", TEXT + "\x01" + "\x1bd" * 5, "世界"),
    (380, "Alt+D handles Unicode word boundaries", "delete second 世界", TEXT + "\x01" + "\x1bd" * 6, ""),

    # handles yank in middle of text
    (400, "handles yank in middle of text", "yank middle", "word\x05\x17hello world\x01" + RIGHT * 6 + "\x19", "hello wordworld"),

    # handles yank-pop in middle of text
    (415, "handles yank-pop in middle of text", "after Ctrl+Y", "FIRST\x05\x17SECOND\x05\x17hello world\x01" + RIGHT * 6 + "\x19", "hello SECONDworld"),
    (415, "handles yank-pop in middle of text", "after Alt+Y", "FIRST\x05\x17SECOND\x05\x17hello world\x01" + RIGHT * 6 + "\x19\x1by", "hello FIRSTworld"),

    # does nothing when undo stack is empty
    (440, "does nothing when undo stack is empty", "undo empty", "\x1b[45;5u", ""),

    # coalesces consecutive word characters into one undo unit
    (447, "coalesces consecutive word characters into one undo unit", "after typing", WORD, WORD),
    (447, "coalesces consecutive word characters into one undo unit", "undo 1", WORD + "\x1b[45;5u", "hello"),
    (447, "coalesces consecutive word characters into one undo unit", "undo 2", WORD + "\x1b[45;5u\x1b[45;5u", ""),

    # undoes spaces one at a time
    (472, "undoes spaces one at a time", "after typing", "hello  ", "hello  "),
    (472, "undoes spaces one at a time", "undo 1", "hello  \x1b[45;5u", "hello "),
    (472, "undoes spaces one at a time", "undo 2", "hello  \x1b[45;5u\x1b[45;5u", "hello"),
    (472, "undoes spaces one at a time", "undo 3", "hello  \x1b[45;5u\x1b[45;5u\x1b[45;5u", ""),

    # undoes backspace
    (494, "undoes backspace", "after backspace", "hello\x7f", "hell"),
    (494, "undoes backspace", "after undo", "hello\x7f\x1b[45;5u", "hello"),

    # undoes forward delete
    (509, "undoes forward delete", "after delete", "hello\x01" + RIGHT + "\x1b[3~", "hllo"),
    (509, "undoes forward delete", "after undo", "hello\x01" + RIGHT + "\x1b[3~\x1b[45;5u", "hello"),

    # undoes Ctrl+W (delete word backward)
    (526, "undoes Ctrl+W (delete word backward)", "after typing", WORD, WORD),
    (526, "undoes Ctrl+W (delete word backward)", "after Ctrl+W", WORD + "\x17", "hello "),
    (526, "undoes Ctrl+W (delete word backward)", "after undo", WORD + "\x17\x1b[45;5u", WORD),

    # undoes Ctrl+K (delete to line end)
    (549, "undoes Ctrl+K (delete to line end)", "after typing", WORD, WORD),
    (549, "undoes Ctrl+K (delete to line end)", "after Ctrl+K", WORD + "\x01" + RIGHT * 6 + "\x0b", "hello "),
    (549, "undoes Ctrl+K (delete to line end)", "after undo", WORD + "\x01" + RIGHT * 6 + "\x0b\x1b[45;5u", WORD),

    # undoes Ctrl+U (delete to line start)
    (573, "undoes Ctrl+U (delete to line start)", "after typing", WORD, WORD),
    (573, "undoes Ctrl+U (delete to line start)", "after Ctrl+U", WORD + "\x01" + RIGHT * 6 + "\x15", "world"),
    (573, "undoes Ctrl+U (delete to line start)", "after undo", WORD + "\x01" + RIGHT * 6 + "\x15\x1b[45;5u", WORD),

    # undoes yank
    (597, "undoes yank", "after Ctrl+W and Ctrl+Y", "hello \x17\x19", "hello "),
    (597, "undoes yank", "after undo", "hello \x17\x19\x1b[45;5u", ""),

    # undoes paste atomically
    (614, "undoes paste atomically", "after paste", WORD + "\x01" + RIGHT * 5 + "\x1b[200~beep boop\x1b[201~", "hellobeep boop world"),
    (614, "undoes paste atomically", "after undo", WORD + "\x01" + RIGHT * 5 + "\x1b[200~beep boop\x1b[201~\x1b[45;5u", WORD),

    # undoes Alt+D (delete word forward)
    (630, "undoes Alt+D (delete word forward)", "after Alt+D", WORD + "\x01\x1bd", " world"),
    (630, "undoes Alt+D (delete word forward)", "after undo", WORD + "\x01\x1bd\x1b[45;5u", WORD),

    # cursor movement starts new undo unit
    (643, "cursor movement starts new undo unit", "after typing", "abc\x01\x05de", "abcde"),
    (643, "cursor movement starts new undo unit", "undo 1", "abc\x01\x05de\x1b[45;5u", "abc"),
    (643, "cursor movement starts new undo unit", "undo 2", "abc\x01\x05de\x1b[45;5u\x1b[45;5u", ""),
]

# Input.render(width) assertions that do not have a production component surface.
RENDER_CASES = {
    38: "Input constructor prompt/placeholder/placeholderStyle",
    55: "Input.render(width) wide CJK/fullwidth overflow",
    88: "Input.render(width) horizontal scroll cursor visibility",
}

CASE_RE = re.compile(
    r"""\b(?:test|it)(?:\.(?:skip|only|todo|concurrent|sequential))?\s*\(\s*(['"`])((?:\\.|(?!\1).)*)\1"""
)

EXTENSION = r"""
import fs from "node:fs";

const write = (name, value) => {
  const temporary = `${name}.tmp`;
  fs.writeFileSync(temporary, JSON.stringify(value));
  fs.renameSync(temporary, name);
};

export default pi => {
  pi.on("session_start", async (event, ctx) => {
    const probes = JSON.parse(fs.readFileSync("probes.json", "utf8"));
    fs.writeFileSync("ready", "1");
    for (let index = 0; index < probes.length; index++) {
      write("state", { phase: "open", index });
      const value = await ctx.ui.input(`probe ${index}`);
      write(`result-${index}.json`, { value });
    }
    write("state", { phase: "done" });
  });
};
"""


def literal_cases(suite: Path) -> dict[int, str]:
    text = suite.read_text(errors="ignore")
    cases = {}
    for match in CASE_RE.finditer(text):
        line = text[: match.start()].count("\n") + 1
        cases[line] = match.group(2).replace("\\n", " ").replace("\\'", "'")
    return cases


def upstream_env() -> dict[str, str]:
    env = {key: os.environ[key] for key in ("PATH", "TMPDIR", "LANG", "LC_ALL", "HOME") if key in os.environ}
    env["PI_OFFLINE"] = "1"
    env["PI_SKIP_VERSION_CHECK"] = "1"
    return env


def run_upstream(upstream: Path, suite: Path) -> int:
    result = subprocess.run(
        ["node", "--test", "--test-reporter=tap", str(suite)],
        cwd=upstream,
        env=upstream_env(),
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
    )
    counts = {}
    for line in result.stdout.splitlines():
        match = re.match(r"^# (tests|pass|fail|cancelled|skipped|todo) (\d+)$", line.strip())
        if match:
            counts[match.group(1)] = int(match.group(2))
    expected = {"tests": 36, "pass": 36, "fail": 0, "cancelled": 0, "skipped": 0, "todo": 0}
    if result.returncode or counts != expected:
        print(result.stdout)
        raise RuntimeError(f"upstream suite did not produce the expected 36/36 result: exit={result.returncode} counts={counts}")
    print(f"upstream oracle: {suite.name}: 36 tests, 36 passed, 0 failed, 0 skipped")
    return 0


def _pump(master: int, screen: bytearray) -> None:
    readable, _, _ = select.select([master], [], [], 0.05)
    if not readable:
        return
    try:
        chunk = os.read(master, 65536)
    except OSError:
        return
    if chunk:
        screen.extend(chunk)


def _read_json(path: Path):
    try:
        text = path.read_text()
        return json.loads(text) if text else None
    except (OSError, json.JSONDecodeError):
        return None


def run_probes(executable: Path, probes: list[dict], mode: str, timeout: float) -> list[str]:
    with tempfile.TemporaryDirectory(prefix="pi-input-probe-") as temporary:
        root = Path(temporary)
        (root / "capture.mjs").write_text(EXTENSION)
        (root / "probes.json").write_text(json.dumps(probes))

        env = {
            key: os.environ[key]
            for key in ("PATH", "TMPDIR", "LANG", "LC_ALL", "SHELL", "USER")
            if key in os.environ
        }
        env.update(
            HOME=str(root),
            PI_CODING_AGENT_DIR=str(root),
            PI_OFFLINE="1",
            PI_SKIP_VERSION_CHECK="1",
            TERM="xterm-256color",
            XDG_CONFIG_HOME=str(root),
            XDG_CACHE_HOME=str(root),
            XDG_DATA_HOME=str(root),
        )

        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
        process = subprocess.Popen(
            [str(executable), "--offline", "--no-session", "--tui-mode", mode, "-e", str(root / "capture.mjs")],
            cwd=root,
            env=env,
            stdin=slave,
            stdout=slave,
            stderr=slave,
            close_fds=True,
        )
        os.close(slave)
        screen = bytearray()

        def wait_for(predicate, description: str) -> None:
            deadline = time.monotonic() + timeout
            while time.monotonic() < deadline:
                if predicate():
                    return
                if process.poll() is not None:
                    tail = bytes(screen[-3000:]).decode("utf-8", "replace")
                    raise RuntimeError(f"{executable.name} exited while waiting for {description}: {tail}")
                _pump(master, screen)
            tail = bytes(screen[-3000:]).decode("utf-8", "replace")
            raise TimeoutError(f"{executable.name} timed out waiting for {description}: {tail}")

        def state():
            return _read_json(root / "state") or {}

        try:
            wait_for(lambda: (root / "ready").exists(), "extension ready")
            wait_for(
                lambda: not (termios.tcgetattr(master)[3] & (termios.ICANON | termios.ECHO)),
                "raw terminal",
            )
            values = []
            for index, probe in enumerate(probes):
                wait_for(
                    lambda index=index: state() == {"phase": "open", "index": index},
                    f"dialog {index}",
                )
                # The state marker is written just before ctx.ui.input(); wait
                # until the dialog title reaches the terminal so keys cannot be
                # delivered to the previous screen.
                wait_for(
                    lambda index=index: f"probe {index}".encode() in screen,
                    f"dialog {index} title",
                )
                os.write(master, probe["keys"].encode() + b"\r")
                wait_for(lambda index=index: (root / f"result-{index}.json").exists(), f"result {index}")
                result = _read_json(root / f"result-{index}.json")
                if result is None or "value" not in result:
                    raise RuntimeError(f"{executable.name} cancelled dialog {index}: {result!r}")
                values.append(result["value"])
            wait_for(lambda: state().get("phase") == "done", "extension completion")
            os.write(master, b"\x04")
            deadline = time.monotonic() + 5
            while process.poll() is None and time.monotonic() < deadline:
                _pump(master, screen)
            return values
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
            os.close(master)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path, help="built pinned Pi checkout")
    parser.add_argument("--suite", required=True, type=Path, help="pinned input.test.ts")
    parser.add_argument("--pi", required=True, type=Path, help="official Pi executable")
    parser.add_argument("--rust", required=True, type=Path, help="Rust pi-port executable")
    parser.add_argument("--modes", default="regular,fullscreen", help="comma-separated --tui-mode values")
    parser.add_argument("--timeout", type=float, default=20.0, help="seconds per dialog/process wait")
    args = parser.parse_args()

    upstream = args.upstream.resolve(strict=True)
    suite = args.suite if args.suite.is_absolute() else upstream / args.suite
    suite = suite.resolve(strict=True)
    literals = literal_cases(suite)
    probe_lines = {probe[0] for probe in PROBES}
    unknown = probe_lines - literals.keys()
    if unknown:
        parser.error(f"probe lines not found in suite: {sorted(unknown)}")
    for line, title, _, _, _ in PROBES:
        if literals[line] != title:
            parser.error(f"probe title mismatch at line {line}: {title!r} != {literals[line]!r}")
    missing = literals.keys() - probe_lines - RENDER_CASES.keys()
    if missing:
        parser.error(f"literal cases have no probe or render disposition: {sorted(missing)}")
    if len(literals) != 36:
        parser.error(f"expected 36 literal cases, found {len(literals)}")

    run_upstream(upstream, suite)
    print(f"literal cases: {len(literals)}; replayed: {len(probe_lines)}; render-only: {len(RENDER_CASES)}")

    probes = [{"keys": probe[3]} for probe in PROBES]
    modes = [mode.strip() for mode in args.modes.split(",") if mode.strip()]
    failures = 0
    for mode in modes:
        print(f"mode {mode}: running {len(probes)} dialogs on {args.pi.name} and {args.rust.name}")
        pi_values = run_probes(args.pi.resolve(strict=True), probes, mode, args.timeout)
        rust_values = run_probes(args.rust.resolve(strict=True), probes, mode, args.timeout)
        for probe, pi_value, rust_value in zip(PROBES, pi_values, rust_values):
            line, title, label, _, expected = probe
            if pi_value != expected or rust_value != expected or pi_value != rust_value:
                failures += 1
                print(
                    f"FAIL line {line} {title!r} probe {label!r}: "
                    f"expected={expected!r} pi={pi_value!r} rust={rust_value!r}"
                )

    verified = len(probe_lines)
    print(
        f"result: {verified} replayed cases x {len(modes)} modes x 2 binaries; "
        f"{len(RENDER_CASES)} render cases are out of scope for dialogs; failures={failures}"
    )
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
