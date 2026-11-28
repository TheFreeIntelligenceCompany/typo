#!/usr/bin/env python3
"""Deterministic PTY differential for fullscreen mouse reports.

Usage: python3 tests/reference/fullscreen-mouse-parity.py /path/to/pi /path/to/pi-port

Compares Pi 1.0.0 with the Rust port on the two user-visible mouse controls of
the fullscreen transcript:

* wheel scrolling, including ``fullscreenWheelScrollLines`` line counts
  (``auto`` plus explicit 1..100 values),
* drag selection highlighting, which drives ``fullscreenCopyOnSelect``.

Copy-on-select itself is asserted for the port only. Pi's darwin build writes
NSPasteboard through its native clipboard helper, so exercising copy in Pi
would clobber the developer's real clipboard; the port's copy path is instead
verified with the OSC 52 fallback that it uses over SSH. For the same reason
every port launch here runs with a private ``PATH``, so no ``pbcopy``/``xclip``
helper can be discovered even when a case accidentally reaches the clipboard.

Evidence class: TRUE-PTY. Requires pty.openpty() and a local terminal model; no
provider, network, credentials, or model calls.
"""
import json
import os
import re
import sys
import tempfile
import time
from contextlib import ExitStack
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_cells import Pty, base_env  # noqa: E402

WIDTH = 70
HEIGHT = 24
MESSAGES = 30
# A report well inside the transcript area, away from the prompt box and the
# jump-to-latest indicator.
WHEEL_X = 30
WHEEL_Y = 10
LABEL = re.compile(r"viewport-(\d+)")


def prepare(root, settings=None):
    values = {
        "quietStartup": True,
        "enabledModels": ["fake/a"],
        # Keep the transcript free of overlays so cell comparison is exact.
        "fullscreenScrollbar": "hidden",
    }
    if settings:
        values.update(settings)
    (root / "settings.json").write_text(json.dumps(values))
    (root / "models.json").write_text(json.dumps({
        "providers": {"fake": {
            "api": "openai-completions",
            "apiKey": "fixture",
            "baseUrl": "http://127.0.0.1:1/v1",
            "models": [{"id": "a"}],
        }},
    }))


def viewport_rows(root, count):
    stamp = "2026-01-01T00:00:00.000Z"
    rows = [{
        "type": "session", "version": 3, "id": f"mouse-{count}",
        "cwd": str(root.resolve()), "timestamp": stamp,
    }]
    parent = None
    for index in range(count):
        role = "assistant" if index % 2 else "user"
        message = {
            "role": role,
            "content": [{"type": "text", "text": f"viewport-{index:02}"}],
            "timestamp": index + 1,
        }
        if role == "assistant":
            message.update({
                "api": "openai-completions", "provider": "fake", "model": "a",
                "usage": {"input": 1, "output": 1, "cacheRead": 0,
                          "cacheWrite": 0, "totalTokens": 2,
                          "cost": {"input": 0, "output": 0, "cacheRead": 0,
                                   "cacheWrite": 0, "total": 0}},
                "stopReason": "stop",
            })
        entry_id = f"m{index}"
        rows.append({
            "type": "message", "id": entry_id, "parentId": parent,
            "timestamp": stamp, "message": message,
        })
        parent = entry_id
    return rows


def launch(exe, settings=None, env_extra=None):
    stack = ExitStack()
    root = Path(stack.enter_context(tempfile.TemporaryDirectory(prefix="fullscreen-mouse-parity-")))
    sessions = root / "sessions" / "parity"
    sessions.mkdir(parents=True, exist_ok=True)
    session = sessions / f"mouse-{MESSAGES}.jsonl"
    session.write_text("".join(
        json.dumps(row) + "\n" for row in viewport_rows(root, MESSAGES)))
    prepare(root, settings)
    extra = {"PATH": str(root / "bin")}
    if env_extra:
        extra.update(env_extra)
    command = [
        exe, "--offline", "--tui-mode", "fullscreen", "--use-theme", "dark",
        "--model", "fake/a", "--session", str(session),
    ]
    env = base_env(root, extra)
    rg = root / "bin" / "rg"
    rg.write_text('#!/bin/sh\necho "ripgrep 14.1.1"\n')
    rg.chmod(0o755)
    proc = Pty(exe, command[1:], env, root, WIDTH, HEIGHT)
    stack.callback(proc.close)
    if not proc.settle(1.2, 30):
        stack.close()
        raise AssertionError(f"{exe} did not settle: {bytes(proc.raw[-800:])!r}")
    return proc, stack


def send(proc, data, seconds=0.2, rounds=8):
    os.write(proc.master, data)
    proc.settle(seconds, rounds)


def wheel(proc, up=True):
    send(proc, b"\x1b[<64;%d;%dM" % (WHEEL_X, WHEEL_Y) if up
         else b"\x1b[<65;%d;%dM" % (WHEEL_X, WHEEL_Y))


def settle_after_repaint(proc):
    """The first wheel round trip must restore the initial transcript rows."""
    before = label_positions(proc)
    wheel(proc, up=True)
    wheel(proc, up=False)
    assert label_positions(proc) == before, "wheel round trip changed visible history"


def label_positions(proc):
    found = {}
    for row, line in enumerate(proc.screen.snapshot()):
        match = LABEL.search(line["text"])
        if match:
            found[int(match.group(1))] = (row, line["text"].index(match.group(0)))
    return found


def inverse_text(proc):
    cells = []
    for row, line in enumerate(proc.screen.grid):
        text = "".join(cell.text for cell in line if "inverse" in cell.attrs)
        if text.strip():
            cells.append((row, text))
    return cells


def drag(proc, start, end):
    """Press at `start`, drag to `end`, release. Cells are 0-based."""
    (row0, col0), (row1, col1) = start, end
    send(proc, b"\x1b[<0;%d;%dM" % (col0 + 1, row0 + 1), 0.15, 4)
    send(proc, b"\x1b[<32;%d;%dM" % (col1 + 1, row1 + 1), 0.2, 6)
    send(proc, b"\x1b[<0;%d;%dm" % (col1 + 1, row1 + 1), 0.3, 10)


def wheel_case(exe, lines, events=1, gap=0.3):
    """One wheel event moves exactly `lines` transcript rows.

    The rows between events stay above the gesture gap, so `auto` replays the
    unaccelerated step and every event adds the same amount.
    """
    proc, stack = launch(exe, {"fullscreenWheelScrollLines": lines,
                        "fullscreenCopyOnSelect": False})
    try:
        settle_after_repaint(proc)
        before = label_positions(proc)
        assert before, f"{lines}: empty transcript"
        for _ in range(events):
            wheel(proc, up=True)
            time.sleep(gap)
        after = label_positions(proc)
        assert after, f"{lines}: transcript vanished"
        step = lines if isinstance(lines, int) else 1
        expected = step * events
        moved = {}
        for label, (row, _) in before.items():
            if label in after:
                moved[label] = after[label][0] - row
        assert moved, f"{lines}: no shared rows"
        # Scrolling back moves every visible row down the screen by exactly the
        # requested amount; rows pushed past the viewport simply disappear.
        for label, delta in moved.items():
            assert delta == expected, (
                f"{lines}: {label} moved {delta} rows, expected {expected} "
                f"(before={before[label][0]}, after={after[label][0]})")
        assert any(moved.values()), f"{lines}: nothing moved"
        return dict(deltas=sorted(set(moved.values())))
    finally:
        stack.close()


def selection_case(exe):
    """Drag selection paints the same cells as Pi, for one and several rows."""
    proc, stack = launch(exe, {"fullscreenCopyOnSelect": False,
                        "fullscreenWheelScrollLines": 1})
    try:
        settle_after_repaint(proc)
        positions = label_positions(proc)
        last = positions[MESSAGES - 1]
        row0 = last[0]
        col0 = last[1]
        drag(proc, (row0, col0), (row0, col0 + len("viewport-29") - 1))
        single = inverse_text(proc)
        text = "".join(t for _, t in single)
        assert text == "viewport-29", f"single row selection {single!r}"
        assert single[0][0] == row0, f"selection row {single!r} != {row0}"

        # An all-motion report after releasing the button leaves the highlight in place.
        send(proc, b"\x1b[<35;%d;%dM" % (col0 + 1, row0), 0.2, 4)
        assert inverse_text(proc) == single

        third = positions[MESSAGES - 3]
        drag(proc, (third[0], third[1]), (row0, col0 + len("viewport-29") - 1))
        multi = inverse_text(proc)
        names = [LABEL.search(t) for _, t in multi]
        assert all(names), f"multi row selection {multi!r}"
        labels = [f"viewport-{int(m.group(1)):02}" for m in names]
        assert labels == [f"viewport-{index:02}"
                          for index in range(MESSAGES - 3, MESSAGES)], \
            f"multi row labels {labels!r}"
        # Upstream pads intermediate rows to the terminal width, so compare
        # their content and keep the first/last row exact.
        # Rows that do not hold the focus are padded to the right edge.
        width = proc.screen.width
        for row, text in multi[:-1]:
            label_text = LABEL.search(text).group(0)
            assert text.startswith(" viewport-") or text.startswith("viewport-"), \
                f"pad row {row} text {text!r}"
            assert text.strip() == label_text, f"pad row {row} content {text!r}"
            assert len(text) == width or len(text) == width - 1, \
                f"pad row {row} not padded to the right edge: {len(text)} of {width}"
        assert multi[-1][1].strip() == "viewport-29", \
            f"last selected row {multi[-1]!r}"
        rows = [row for row, _ in multi]
        assert rows == sorted(rows), f"selection rows not ordered {rows!r}"
        return dict(rows=len(multi), labels=labels)
    finally:
        stack.close()


def copy_case(exe, automatic=True):
    """Port-only: copy on select emits OSC 52 and flashes "Copied!"."""
    proc, stack = launch(
        exe,
        {"fullscreenCopyOnSelect": automatic, "fullscreenWheelScrollLines": 1},
        env_extra={"SSH_CONNECTION": "10.0.0.1 4242 10.0.0.2 22"},
    )
    try:
        settle_after_repaint(proc)
        start = len(proc.raw)
        positions = label_positions(proc)
        chosen = MESSAGES - (1 if automatic else 3)
        label = f"viewport-{chosen:02}"
        row0, col0 = positions[chosen]
        drag(proc, (row0, col0), (row0, col0 + len(label) - 1))
        if not automatic:
            assert b"\x1b]52;c;" not in proc.raw[start:]
            send(proc, b"\x18", 0.3, 8)
        raw = bytes(proc.raw[start:]).decode("utf-8", "replace")
        payloads = re.findall(r"\x1b\]52;c;([A-Za-z0-9+/=]*)\x07", raw)
        assert payloads, "no OSC 52 clipboard write"
        import base64
        decoded = [base64.b64decode(payload).decode() for payload in payloads]
        assert decoded == [label], f"OSC 52 payload {decoded!r}"
        flashes = [text for _, text in inverse_text(proc)]
        assert any(text.strip() == "Copied!" for text in flashes), \
            f"missing Copied! flash {flashes!r}"
        return dict(payload=decoded[0])
    finally:
        stack.close()


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    pi, rust = map(os.path.abspath, sys.argv[1:])
    cases = [
        ("wheel auto", lambda exe: wheel_case(exe, "auto")),
        ("wheel 1 line", lambda exe: wheel_case(exe, 1)),
        ("wheel 3 lines", lambda exe: wheel_case(exe, 3)),
        ("wheel 3 events", lambda exe: wheel_case(exe, 1, events=3)),
        ("selection", selection_case),
    ]
    failures = []
    for label, case in cases:
        results = {}
        for name, exe in (("pi", pi), ("rust", rust)):
            try:
                results[name] = case(exe)
            except AssertionError as error:
                failures.append(f"{label}/{name}: {error}")
                print(f"FAIL {label}/{name}: {error}")
        if len(results) == 2 and results["pi"] != results["rust"]:
            failures.append(f"{label}: pi={results['pi']!r} rust={results['rust']!r}")
            print(f"FAIL {label}: pi={results['pi']!r} rust={results['rust']!r}")
        elif len(results) == 2:
            print(f"ok   {label}: {results['rust']!r}")
    try:
        print(f"ok   copy on select (port only): {copy_case(rust)!r}")
        print(f"ok   Ctrl+X selection copy (port only): {copy_case(rust, False)!r}")
    except AssertionError as error:
        failures.append(f"copy on select: {error}")
        print(f"FAIL copy on select: {error}")
    if failures:
        print(f"\n{len(failures)} failure(s)")
        return 1
    print("\nwheel and selection comparisons passed; Rust clipboard checks passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
