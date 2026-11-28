#!/usr/bin/env python3
"""Paired PTY differential for production stdin reassembly: Pi 1.0.0 vs Rust port.

Usage: python3 tests/reference/stdin-reassembly.py /path/to/pi /path/to/pi-port

Every case drives a real executable through a real PTY, so the bytes cross the
production transport -> UTF-8 decode -> StdinBuffer -> key path and extension
listeners run exactly as they do for a user. A capture extension records the
text handed to the agent on submit; both binaries must produce the same text
and the expected text. No provider or network endpoint is contacted.

Cases:
  lone-escape       "abc", Escape alone, then "x" (escape is a key, not Alt+x)
  slow-alt          "abc", Escape+50ms+x one write (one coalesced Alt key)
  esc-kitty-release ESC + kitty release in one write, then "b"
  kitty-duplicate   kitty printable plus its raw character, then "b"
  paste-chunks      bracketed paste content and terminator split across writes
  utf8-split        one code point split at every byte boundary, then "!"
  resize-idle       text, a resize, an idle pause, more text
  typeahead         keys written before the session is ready, then submit
  transform-order   an extension rewrites "a" while "ab" sits in one read
  eof               master close while the editor is idle must end the process
"""
import json
import os
import pty
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_cells import Pty, base_env  # noqa: E402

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


TRANSFORM_EXT = r"""
import fs from "node:fs";
export default pi => {
  pi.on("session_start", (_, ctx) => {
    ctx.ui.onTerminalInput(data => {
      fs.appendFileSync("seen", JSON.stringify(data) + "\n");
      if (data === "a") return {data: "XY"};
      if (data === "b") return {data: "Z"};
      if (data.charCodeAt(0) === 0xd83e) return {data:"H"};
      if (data.charCodeAt(0) === 0xdd80) return {data:"L"};
    });
    fs.writeFileSync("ready", "1");
  });
  pi.on("input", (event) => {
    fs.appendFileSync("captured", JSON.stringify(event.text) + "\n");
    return {action: "handled"};
  });
};
"""


def captured(root):
    path = root / "captured"
    if not path.exists():
        return None
    lines = [json.loads(line) for line in path.read_text().splitlines() if line]
    return lines[-1] if lines else None


def wait_ready(root, term, timeout=25):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        term.read_some(0.05)
        if (root / "ready").exists():
            return
        assert term.proc.poll() is None, "binary exited before session_start"
    raise AssertionError("session_start never ran")


def start(binary, root, early=b"", transform=False):
    (root / "capture.mjs").write_text(TRANSFORM_EXT if transform else EXT)
    env = base_env(root)
    term = Pty(
        str(binary),
        ["--offline", "--no-session", "-e", str(root / "capture.mjs")],
        env,
        str(root),
    )
    if early:
        os.write(term.master, early)
    wait_ready(root, term)
    # `ready` is written from session_start; give the editor a few frames to
    # attach its input handler without waiting for a fully quiet screen.
    deadline = time.monotonic() + 0.4
    while time.monotonic() < deadline:
        term.read_some(0.05)
    return term


def submit(term, root, payload, pause=0.0):
    for chunk in payload:
        os.write(term.master, chunk)
        time.sleep(pause)
    os.write(term.master, b"\r")
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        term.read_some(0.05)
        text = captured(root)
        if text is not None:
            return text
    raise AssertionError("submit was never captured")


# (name, early bytes, chunks, inter-chunk pause, expected text)
CASES = [
    ("lone-escape", b"", [b"abc", b"\x1b", b"x"], 0.12, "abcx"),
    ("slow-alt", b"", [b"abc", b"\x1bx"], 0.12, "abc"),
    ("esc-kitty-release", b"", [b"\x1b\x1b[27;1:3u", b"b"], 0.12, "b"),
    ("kitty-duplicate", b"", [b"\x1b[224u\xc3\xa0", b"b"], 0.05, "\u00e0b"),
    (
        "paste-chunks",
        b"",
        [b"\x1b[200~hello ", b"world", b"\x1b[201", b"~"],
        0.05,
        "hello world",
    ),
    (
        "utf8-split",
        b"",
        [b"\xe4", b"\xb8", b"\x96!", b"\x7f"],
        0.05,
        "\u4e16",
    ),
    ("resize-idle", b"", [b"ab"], 0.0, "abc"),
    ("typeahead", b"ab", [b"c"], 0.0, "abc"),
    ("transform-order", b"", [b"ab"], 0.0, "XYZ"),
    ("utf16-listeners", b"", ["A🦀B".encode()], 0.0, "AHLB"),
]


def run_editor_cases(binary, root):
    results = []
    for name, early, chunks, pause, expected in CASES:
        case_root = root / name
        case_root.mkdir()
        term = start(binary, case_root, early, transform=name in ("transform-order","utf16-listeners"))
        try:
            if name == "resize-idle":
                os.write(term.master, b"ab")
                term.resize(100, 30)
                time.sleep(0.5)
                text = submit(term, case_root, [b"c"])
            else:
                text = submit(term, case_root, list(chunks), pause)
            if name == "transform-order":
                seen = [json.loads(line) for line in (case_root / "seen").read_text().splitlines()]
                assert seen == ["a", "b", "\r"], f"unexpected listener calls: {seen!r}"
        finally:
            term.close()
        results.append({"case": name, "captured": text, "expected": expected,
                        "ok": text == expected})
    return results


def run_eof_case(binary, root):
    case_root = root / "eof"
    case_root.mkdir()
    term = start(binary, case_root)
    os.write(term.master, b"abc")
    timeout = time.monotonic() + 0.3
    while time.monotonic() < timeout:
        term.read_some(0.05)
    os.close(term.master)
    try:
        code = term.proc.wait(timeout=8)
        exited = True
    except subprocess.TimeoutExpired:
        term.proc.kill()
        term.proc.wait()
        code = None
        exited = False
    return {"case": "eof", "exited": exited, "exit_code": code, "ok": exited}


def main():
    if len(sys.argv) != 3:
        print(__doc__.strip().splitlines()[2], file=sys.stderr)
        return 2
    binaries = [Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()]
    with tempfile.TemporaryDirectory(prefix="stdin-reassembly-") as temp:
        root = Path(temp)
        runs = []
        for index, binary in enumerate(binaries):
            binary_root = root / ("pi" if index == 0 else "rust")
            binary_root.mkdir()
            cases = run_editor_cases(binary, binary_root)
            cases.append(run_eof_case(binary, binary_root))
            runs.append(cases)
        pi, rust = runs
        mismatches = []
        for left, right in zip(pi, rust):
            if left["case"] == "eof":
                if not left["exited"] or not right["exited"] or left["exit_code"] != right["exit_code"]:
                    mismatches.append({"case": "eof", "pi": left, "rust": right})
                continue
            if not (left["ok"] and right["ok"] and left["captured"] == right["captured"]):
                mismatches.append({"case": left["case"], "pi": left, "rust": right})
        print(json.dumps({"pi": pi, "rust": rust, "mismatches": mismatches}, indent=2))
        return 1 if mismatches else 0


if __name__ == "__main__":
    sys.exit(main())
