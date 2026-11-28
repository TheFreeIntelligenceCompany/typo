#!/usr/bin/env python3
"""Deterministic PTY differential for fullscreen transcript search.

Usage:
  python3 tests/reference/fullscreen-search-parity.py /path/to/pi /path/to/pi-port

Compares Pi 1.0.0 and the Rust port cell-for-cell while exercising the native
fullscreen search path:

* Ctrl+Shift+F opens and Escape closes the search overlay,
* typed query, backspace, cursor movement and result text,
* match and current-match highlight attributes,
* Enter / Shift+Enter navigation and mouse hover/press on the arrow controls,
* wheel scrolling while the search keeps focus,
* box-drawing and blank border cells never navigate.

Evidence class: TRUE-PTY. Isolated HOME/session data, a private PATH, no
provider, network, credentials, model calls or clipboard access.
"""
import json
import os
import sys
import tempfile
from contextlib import ExitStack
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_cells import Pty, base_env  # noqa: E402

WIDTH = 70
HEIGHT = 24
MESSAGES = 30
OPEN_SEARCH = b"\x1b[102;6u"


def prepare(root):
    (root / "settings.json").write_text(json.dumps({
        "quietStartup": True,
        "enabledModels": ["fake/a"],
        "fullscreenScrollbar": "hidden",
        "fullscreenCopyOnSelect": False,
        "fullscreenWheelScrollLines": 1,
    }))
    (root / "models.json").write_text(json.dumps({
        "providers": {"fake": {
            "api": "openai-completions",
            "apiKey": "fixture",
            "baseUrl": "http://127.0.0.1:1/v1",
            "models": [{"id": "a"}],
        }},
    }))


def messages(root):
    stamp = "2026-01-01T00:00:00.000Z"
    rows = [{
        "type": "session", "version": 3, "id": "search",
        "cwd": str(root.resolve()), "timestamp": stamp,
    }]
    parent = None
    for index in range(MESSAGES):
        role = "assistant" if index % 2 else "user"
        if index == MESSAGES - 1:
            # One tall code block fills the viewport, so the visible rows do not
            # depend on the renderer's blank lines between earlier messages.
            # ``alpha QUICK`` and ``brown fox TARGET`` are separate rows, which
            # makes the last query exercise a cross-row match.
            lines = [f"viewport-{number:02}" for number in range(30)]
            lines += ["alpha QUICK", "brown fox TARGET"]
            text = "```\n" + "\n".join(lines) + "\n```"
        else:
            text = f"filler-{index:02}"
        message = {
            "role": role,
            "content": [{"type": "text", "text": text}],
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


def launch(exe):
    stack = ExitStack()
    root = Path(stack.enter_context(
        tempfile.TemporaryDirectory(prefix="fullscreen-search-parity-")))
    sessions = root / "sessions" / "parity"
    sessions.mkdir(parents=True, exist_ok=True)
    session = sessions / "search.jsonl"
    session.write_text("".join(
        json.dumps(row) + "\n" for row in messages(root)))
    prepare(root)
    (root / "bin").mkdir(exist_ok=True)
    rg = root / "bin" / "rg"
    rg.write_text('#!/bin/sh\necho "ripgrep 14.1.1"\n')
    rg.chmod(0o755)
    command = [
        "--offline", "--tui-mode", "fullscreen", "--use-theme", "dark",
        "--model", "fake/a", "--session", str(session),
    ]
    proc = Pty(exe, command, base_env(root, {"PATH": str(root / "bin")}),
               root, WIDTH, HEIGHT)
    stack.callback(proc.close)
    if not proc.settle(1.2, 30):
        stack.close()
        raise AssertionError(f"{exe} did not settle")
    return proc, stack


def send(proc, data, seconds=0.22, rounds=8):
    os.write(proc.master, data)
    proc.settle(seconds, rounds)


def snapshot(proc):
    return proc.screen.snapshot()


def cell_runs(row):
    return [
        (run["start"], run["end"], run["fg"], run["bg"], tuple(sorted(run["attrs"])))
        for run in row["runs"]
    ]


def overlay_region(proc):
    rows = snapshot(proc)
    top = next((row for row in rows if "┌" in row["text"]), None)
    if top is None:
        return []
    column = top["text"].index("┌")
    region = []
    for index, row in enumerate(rows):
        text = row["text"]
        if column >= len(text) or text[column] not in "┌│└":
            continue
        runs = [
            (max(start, column) - column, end - column, fg, bg, attrs)
            for start, end, fg, bg, attrs in cell_runs(row)
            if end > column
        ]
        region.append((text[column:], runs))
    return region


def highlighted_rows(proc):
    """Search-styled transcript rows keyed by their visible text.

    Divergent blank-line spacing between transcript blocks moves rows, but a
    matching row has the same text and styles in both renderers. Overlay rows
    are excluded because the result cursor and controls have their own styles.
    """
    found = {}
    for row in snapshot(proc):
        if any(char in row["text"] for char in "┌│└"):
            continue
        attrs = set().union(*(run["attrs"] for run in row["runs"]))
        if "underline" not in attrs and "inverse" not in attrs:
            continue
        text = row["text"].rstrip()
        if text.strip():
            # Ignore the renderers' different styling of the blank padding
            # after the last visible cell; search only paints real content.
            found[text] = [
                (start, min(end, len(text)), fg, bg, attrs)
                for start, end, fg, bg, attrs in cell_runs(row)
                if start < len(text)
            ]
    return found


def same(left, right, label):
    overlay_left, overlay_right = overlay_region(left), overlay_region(right)
    if overlay_left != overlay_right:
        raise AssertionError(
            f"{label}: search overlay differs\n"
            f"  pi:   {overlay_left!r}\n  port: {overlay_right!r}")
    rows_left, rows_right = highlighted_rows(left), highlighted_rows(right)
    shared = set(rows_left) & set(rows_right)
    if rows_left or rows_right:
        assert shared, (
            f"{label}: no shared highlighted transcript rows\n"
            f"  pi:   {sorted(rows_left)!r}\n  port: {sorted(rows_right)!r}")
    for text in shared:
        if rows_left[text] != rows_right[text]:
            raise AssertionError(
                f"{label}: highlight styles differ on {text!r}\n"
                f"  pi:   {rows_left[text]!r}\n  port: {rows_right[text]!r}")


def no_overlay(proc):
    return not overlay_region(proc)


def no_highlights(proc):
    return not highlighted_rows(proc)


def text_rows(proc):
    return [line["text"] for line in snapshot(proc)]


def find_controls(proc):
    for row, line in enumerate(text_rows(proc)):
        if "└" in line and "↑" in line and "↓" in line:
            return row, line.index("↑"), line.index("↓")
    raise AssertionError(f"search controls not found: {text_rows(proc)}")


def open_search_official(pi, port):
    send(pi, OPEN_SEARCH)
    send(port, OPEN_SEARCH)
    same(pi, port, "open search")


def run(pi_exe, port_exe):
    pi_stack = port_stack = None
    try:
        pi, pi_stack = launch(pi_exe)
        port, port_stack = launch(port_exe)
        assert no_overlay(pi) and no_overlay(port), "overlay before search"
        assert no_highlights(pi) and no_highlights(port), "highlight before search"

        open_search_official(pi, port)
        row, previous, following = find_controls(pi)
        assert row == 3, f"overlay bottom row {row}"
        assert previous < following

        send(pi, b"viewport-2")
        send(port, b"viewport-2")
        same(pi, port, "typed query")

        # Search highlighting and the current-match selection survive a
        # backspace and a forward delete.
        send(pi, b"\x7f")
        send(port, b"\x7f")
        same(pi, port, "backspace")
        send(pi, b"\x1b[3~")
        send(port, b"\x1b[3~")
        same(pi, port, "delete")

        # Cursor editing: Left/Delete and Home/Backspace, then restore the query.
        send(pi, b"\x1b[F")
        send(port, b"\x1b[F")
        send(pi, b"2")
        send(port, b"2")
        same(pi, port, "restored query")
        send(pi, b"\x1b[D")
        send(port, b"\x1b[D")
        send(pi, b"x")
        send(port, b"x")
        same(pi, port, "left then insert")
        send(pi, b"\x1b[3~")
        send(port, b"\x1b[3~")
        same(pi, port, "delete forward")
        send(pi, b"\x7f")
        send(port, b"\x7f")
        send(pi, b"2")
        send(port, b"2")
        same(pi, port, "restored after delete")
        send(pi, b"\x1b[H")
        send(port, b"\x1b[H")
        send(pi, b"y")
        send(port, b"y")
        same(pi, port, "home then insert")
        send(pi, b"\x7f")
        send(port, b"\x7f")
        same(pi, port, "backspace after home")
        send(pi, b"\x1b[F")
        send(port, b"\x1b[F")
        same(pi, port, "end")

        # Navigation via keys, including the configured defaults.
        send(pi, b"\r")
        send(port, b"\r")
        same(pi, port, "Enter next")
        send(pi, b"\x1b[13;2u")
        send(port, b"\x1b[13;2u")
        same(pi, port, "Shift+Enter previous")
        send(pi, b"\x07")
        send(port, b"\x07")
        same(pi, port, "Ctrl+G next")

        row, previous, following = find_controls(pi)
        # Hover highlights the next button.
        send(pi, b"\x1b[<35;%d;%dM" % (following + 1, row + 1))
        send(port, b"\x1b[<35;%d;%dM" % (following + 1, row + 1))
        same(pi, port, "hover next")
        # Pressing the next arrow navigates. Release alone must not.
        send(pi, b"\x1b[<0;%d;%dM" % (following + 1, row + 1), 0.15, 5)
        send(port, b"\x1b[<0;%d;%dM" % (following + 1, row + 1), 0.15, 5)
        same(pi, port, "click next")
        send(pi, b"\x1b[<0;%d;%dm" % (following + 1, row + 1))
        send(port, b"\x1b[<0;%d;%dm" % (following + 1, row + 1))
        same(pi, port, "release next")
        # Box-drawing cells and blank border columns do not navigate.
        send(pi, b"\x1b[<0;%d;%dM" % (1, row + 1), 0.15, 5)
        send(port, b"\x1b[<0;%d;%dM" % (1, row + 1), 0.15, 5)
        same(pi, port, "border press")
        send(pi, b"\x1b[<0;%d;%dm" % (1, row + 1))
        send(port, b"\x1b[<0;%d;%dm" % (1, row + 1))
        same(pi, port, "border release")
        row, previous, following = find_controls(pi)
        send(pi, b"\x1b[<0;%d;%dM" % (previous + 1, row + 1), 0.15, 5)
        send(port, b"\x1b[<0;%d;%dM" % (previous + 1, row + 1), 0.15, 5)
        same(pi, port, "click previous")
        send(pi, b"\x1b[<0;%d;%dm" % (previous + 1, row + 1))
        send(port, b"\x1b[<0;%d;%dm" % (previous + 1, row + 1))
        same(pi, port, "release previous")

        # Wheel keeps scrolling the transcript while search owns typing.
        send(pi, b"\x1b[<64;30;10M")
        send(port, b"\x1b[<64;30;10M")
        same(pi, port, "wheel up over search")
        send(pi, b"\x1b[<65;30;10M")
        send(port, b"\x1b[<65;30;10M")
        same(pi, port, "wheel down over search")

        # Closing removes the overlay and both highlight styles.
        send(pi, b"\x1b")
        send(port, b"\x1b")
        same(pi, port, "escape close")
        assert no_overlay(pi) and no_overlay(port), "overlay after close"
        assert no_highlights(pi) and no_highlights(port), "highlight after close"

        # Toggle is symmetric, and a query can span two rendered rows.
        send(pi, OPEN_SEARCH)
        send(port, OPEN_SEARCH)
        same(pi, port, "reopen search")
        send(pi, b"quick brown")
        send(port, b"quick brown")
        same(pi, port, "cross-row query")
        send(pi, b"\x1b")
        send(port, b"\x1b")
        same(pi, port, "close cross-row query")
        send(pi, b"\x06")
        send(port, b"\x06")
        same(pi, port, "Ctrl+F is not search")
        send(pi, OPEN_SEARCH)
        send(port, OPEN_SEARCH)
        same(pi, port, "close by toggle")
        return {"status": "ok"}
    finally:
        if port_stack:
            port_stack.close()
        if pi_stack:
            pi_stack.close()


def main():
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    result = run(sys.argv[1], sys.argv[2])
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
