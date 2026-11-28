#!/usr/bin/env python3
"""PTY differential for stored terminal-image settings.

Usage:
    python3 tests/reference/terminal-image-pty.py [UPSTREAM] [RUST]

`UPSTREAM` may be the pinned Pi `packages/coding-agent/dist/cli.js` (run with
node) or a native executable. `RUST` defaults to `target/debug/pi-port`.
The script creates a saved session containing a text + 20x20 PNG tool result,
launches both programs with each stored `terminal.images` value in regular and
fullscreen layouts, and checks the negotiated sequence, reserved rows, text
fallback, and fullscreen iTerm2 suppression. It also loads an extension that
imports `Image` and `getCapabilities` from the vendored TUI mirror.

Evidence class: TRUE-PTY. No provider, network, or credentials are used.
"""
from contextlib import contextmanager
import base64
import json
import os
import re
import sys
import tempfile
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_cells import Pty, base_env  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_RUST = ROOT / "target/debug/pi-port"
DEFAULT_UPSTREAM = Path(
    os.environ.get(
        "PI_UPSTREAM",
        "/tmp/pi-v100-darwin-reference/pi/pi",
    )
)
MARKER = "PROBE RESULT"
AFTER = "AFTER IMAGE"
FALLBACK = "[Image: [image/png] 20x20]"
KITTY_RE = re.compile(r"\x1b_Ga=T,f=100,q=2,C=1,c=4,r=2,i=\d+;")
ITERM_RE = re.compile(
    r"\x1b\]1337;File=inline=1;size=87;width=4;height=auto:"
)
EXTENSION = r"""
import {writeFileSync} from "node:fs";
import {Image, getCapabilities} from "@earendil-works/pi-tui";

export default pi => {
  pi.on("session_start", (_event, ctx) => {
    const caps = getCapabilities();
    const report = "CAPS|images=" + String(caps.images) + "|imageClass=" + typeof Image;
    writeFileSync("caps.txt", report);
    ctx.ui.setStatus("caps", report);
  });
};
"""


def png_20x20() -> str:
    """Return a deterministic RGBA PNG, independent of the checked-in literal."""
    width = height = 20
    raw = b"".join(b"\x00" + bytes([255, 0, 0, 255]) * width for _ in range(height))

    def chunk(kind, data):
        return (
            len(data).to_bytes(4, "big")
            + kind
            + data
            + (zlib.crc32(kind + data) & 0xFFFFFFFF).to_bytes(4, "big")
        )

    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", width.to_bytes(4, "big") + height.to_bytes(4, "big") + bytes([8, 6, 0, 0, 0]))
        + chunk(b"IDAT", zlib.compress(raw))
        + chunk(b"IEND", b"")
    )
    return base64.b64encode(png).decode()


def session_rows(root: Path):
    stamp = "2026-01-01T00:00:00.000Z"
    rows = [{"type": "session", "version": 3, "id": "terminal-image-pty",
             "cwd": str(root), "timestamp": stamp}]
    parent = None

    def add(entry_id, message):
        nonlocal parent
        rows.append({"type": "message", "id": entry_id, "parentId": parent,
                     "timestamp": stamp, "message": message})
        parent = entry_id

    add("u", {"role": "user", "content": [{"type": "text", "text": "show image"}],
              "timestamp": 1})
    add("tc", {
        "role": "assistant",
        "content": [{"type": "toolCall", "id": "call-1", "name": "probe", "arguments": {}}],
        "api": "openai-completions", "provider": "fake", "model": "a",
        "usage": {"input": 1, "output": 1, "cacheRead": 0, "cacheWrite": 0,
                  "totalTokens": 2,
                  "cost": {"input": 0, "output": 0, "cacheRead": 0,
                           "cacheWrite": 0, "total": 0}},
        "stopReason": "toolUse", "timestamp": 2,
    })
    add("tr", {
        "role": "toolResult", "toolCallId": "call-1", "toolName": "probe",
        "content": [
            {"type": "text", "text": MARKER},
            {"type": "image", "data": png_20x20(), "mimeType": "image/png"},
        ],
        "details": {}, "isError": False, "timestamp": 3,
    })
    add("a", {
        "role": "assistant",
        "content": [{"type": "text", "text": AFTER}],
        "api": "openai-completions", "provider": "fake", "model": "a",
        "usage": {"input": 1, "output": 1, "cacheRead": 0, "cacheWrite": 0,
                  "totalTokens": 2,
                  "cost": {"input": 0, "output": 0, "cacheRead": 0,
                           "cacheWrite": 0, "total": 0}},
        "stopReason": "stop", "timestamp": 4,
    })
    return rows


def prepare(root: Path, terminal: dict, extension: bool):
    (root / "settings.json").write_text(json.dumps({
        "quietStartup": True,
        "enabledModels": ["fake/a"],
        "terminal": terminal,
    }))
    (root / "models.json").write_text(json.dumps({"providers": {"fake": {
        "api": "openai-completions", "apiKey": "fixture",
        "baseUrl": "http://127.0.0.1:1/v1", "models": [{"id": "a"}],
    }}}))
    sessions = root / "sessions"
    sessions.mkdir(parents=True, exist_ok=True)
    session = sessions / "image.jsonl"
    session.write_text("".join(json.dumps(row) + "\n" for row in session_rows(root)))
    ext = None
    if extension:
        ext = root / "caps.mjs"
        ext.write_text(EXTENSION)
    return session, ext


def command_for(exe: Path):
    if exe.suffix in (".js", ".mjs", ".cjs"):
        return ["node", str(exe)]
    return [str(exe)]


@contextmanager
def launch(exe: Path, terminal: dict, mode: str, extension=False, width=80, height=24):
    with tempfile.TemporaryDirectory(prefix="pi-terminal-image-pty-") as directory:
        root = Path(directory)
        proc = open_session(exe, root, terminal, mode, extension, width, height)
        try:
            assert proc.settle(0.8, 20), f"{exe} did not settle: {bytes(proc.raw)[-800:]!r}"
            if extension:
                proc.settle(0.3, 10)
            yield proc, root
        finally:
            proc.close()


def open_session(exe, root, terminal, mode, extension, width, height):
    session, ext = prepare(root, terminal, extension)
    if ext and exe.suffix in (".js", ".mjs", ".cjs"):
        # Resolve the extension's `@earendil-works/pi-tui` import against the
        # pinned upstream installation instead of the temporary session root.
        linked = exe.parents[3] / "node_modules"
        if linked.is_dir():
            (root / "node_modules").symlink_to(linked, target_is_directory=True)
    program, *prefix = command_for(exe)
    args = [*prefix, "--offline", "--tui-mode", mode, "--use-theme", "dark",
            "--model", "fake/a", "--session", str(session)]
    if ext:
        args.extend(["-e", str(ext)])
    if not program:
        raise AssertionError(f"Unusable executable: {exe}")
    env = base_env(root, {"PI_TEST_CAPS": str(root / "caps.txt")} if extension else None)
    return Pty(program, args, env, root, width, height)


def screen_order(screen, *needles):
    rows = [row["text"] for row in screen]
    positions = []
    for needle in needles:
        position = next((index for index, text in enumerate(rows) if needle in text), None)
        assert position is not None, (needle, rows)
        positions.append(position)
    assert positions == sorted(positions), (needles, positions, rows)
    return positions


def check_case(exe, terminal, mode, kitty, iterm, fallback, extension=False):
    with launch(exe, terminal, mode, extension) as (proc, _):
        raw, screen = bytes(proc.raw), proc.screen.snapshot()
    text = raw.decode("utf-8", "replace")
    has_kitty = bool(KITTY_RE.search(text))
    has_iterm = bool(ITERM_RE.search(text))
    rows = "\n".join(row["text"] for row in screen)
    assert has_kitty == kitty, f"{exe} {terminal} {mode}: kitty={has_kitty} raw={raw[-1200:]!r}"
    assert has_iterm == iterm, f"{exe} {terminal} {mode}: iterm={has_iterm} raw={raw[-1200:]!r}"
    if kitty:
        assert text[KITTY_RE.search(text).end():].startswith(png_20x20() + "\x1b\\"), "Kitty payload differs"
    if iterm:
        assert text[ITERM_RE.search(text).end():].startswith(png_20x20() + "\x07"), "iTerm2 payload differs"
    if fallback:
        assert FALLBACK in rows, f"{exe} {terminal} {mode}: missing fallback rows={screen!r}"
        assert b"\x1b_Ga=T" not in raw and b"\x1b]1337;File=" not in raw, "fallback with image upload"
        screen_order(screen, MARKER, FALLBACK, AFTER)
    else:
        assert FALLBACK not in rows, f"{exe} {terminal} {mode}: unexpected fallback rows={screen!r}"
    return raw, screen, rows


def check_capabilities(exe, terminal, mode, expected):
    wanted = f"CAPS|images={expected}|imageClass=function"
    with launch(exe, terminal, mode, extension=True) as (proc, root):
        proc.settle(0.3, 10)
        raw = bytes(proc.raw).decode("utf-8", "replace")
        caps_path = root / "caps.txt"
        got = caps_path.read_text() if caps_path.exists() else ""
    if wanted not in raw:
        raise AssertionError(
            f"{exe} {terminal} {mode}: missing {wanted!r} in extension output; file={got!r}"
        )
    assert got == wanted, f"{exe} {terminal} {mode}: {got!r} != {wanted!r}"
    return wanted


CASES = (
    ("kitty regular", {"images": "kitty", "showImages": True, "imageWidthCells": 4},
     "regular", (True, False, False)),
    ("kitty fullscreen", {"images": "kitty", "showImages": True, "imageWidthCells": 4},
     "fullscreen", (True, False, False)),
    ("iterm2 regular", {"images": "iterm2", "showImages": True, "imageWidthCells": 4},
     "regular", (False, True, False)),
    ("iterm2 fullscreen", {"images": "iterm2", "showImages": True, "imageWidthCells": 4},
     "fullscreen", (False, False, True)),
    ("images disabled", {"images": False, "showImages": True, "imageWidthCells": 4},
     "regular", (False, False, True)),
    ("showImages off", {"images": "kitty", "showImages": False, "imageWidthCells": 4},
     "regular", (False, False, True)),
)


def main(argv):
    upstream = (Path(argv[1]) if len(argv) > 1 else DEFAULT_UPSTREAM).resolve()
    rust = (Path(argv[2]) if len(argv) > 2 else DEFAULT_RUST).resolve()
    for label, terminal, mode, expected in CASES:
        for exe in (upstream, rust):
            check_case(exe, terminal, mode, *expected)
        print(f"ok {label}")
    for label, terminal, mode, expected in (
        ("extension kitty caps", {"images": "kitty", "showImages": True,
                                  "trueColor": False, "hyperlinks": False},
         "regular", "kitty"),
        ("extension iTerm2 fullscreen caps", {"images": "iterm2", "showImages": True},
         "fullscreen", "null"),
    ):
        for exe in (upstream, rust):
            check_capabilities(exe, terminal, mode, expected)
        print(f"ok {label}")
    print(f"terminal-image PTY parity: {len(CASES) + 2} scenarios matched")


if __name__ == "__main__":
    main(sys.argv)
