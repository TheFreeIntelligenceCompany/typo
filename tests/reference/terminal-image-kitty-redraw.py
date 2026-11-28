#!/usr/bin/env python3
"""Raw-PTY differential for Kitty image lifetimes across redraws.

Usage:
    python3 tests/reference/terminal-image-kitty-redraw.py [UPSTREAM] [RUST]

Both arguments are optional. Each executable is launched in fullscreen mode
with a saved session containing two tool results with *identical* PNG payloads,
then scrolled through the image, redrawn at one width, resized, and quit. The
checks read Kitty APC commands from raw bytes because the VT snapshot model
drops APC payloads:

* one ID per tool result, distinct IDs for identical bytes in different results;
* the first image-bearing frame deletes stale images, later repaints delete
  placements and re-place the same ID instead of retransmitting;
* partial scroll emits cropped source controls;
* a width change retransmits with the same ID;
* quitting deletes all alt-screen images and prints the regular transcript with
  fresh IDs;
* a GIF tool image is converted to PNG before the Kitty transmission.

The official Pi binary is compared with the Rust port by running the same
invariants against each; terminal layout differences are intentionally not
part of this test.

Evidence class: TRUE-PTY. No provider, network, or credentials are used.
"""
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
    os.environ.get("PI_UPSTREAM", "/tmp/pi-v100-darwin-reference/pi/pi")
)
APC_RE = re.compile(rb"\x1b_G([^;\x1b]*)(?:;([^\x1b]*))?\x1b\\")
GIF = "R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw=="
JPEG_PORTRAIT = (
    "/9j/4QAiRXhpZgAASUkqAAgAAAABABIBAwABAAAABgAAAAAAAAD//gAQTGF2YzYyLjExLjEwMAD/"
    "2wBDAAgEBAQEBAUFBQUFBQYGBgYGBgYGBgYGBgYHBwcICAgHBwcGBgcHCAgICAkJCQgICAgJCQoKCgwM"
    "CwsODg4RERT/xABaAAEBAAAAAAAAAAAAAAAAAAAABwEBAQEAAAAAAAAAAAAAAAAAAAIHEAAABwEAAAAAAAAAAAAAAAAAAgQDBbN0NBEAAQUBAAAAAAAAAAAAAAAABgUDALQ2df/AABEIAAEAAgMBEgACEgADEgD/2gAMAwEAAhEDEQA/AJFId6vQ9YYJDvV6HrDDagTDi/DSaTMAmHF+Gk0mZJnsCPsqdt2DPYEfZU7bs//Z"
)


def png_image(width: int = 60, height: int = 60) -> str:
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
        + chunk(
            b"IHDR",
            width.to_bytes(4, "big")
            + height.to_bytes(4, "big")
            + bytes([8, 6, 0, 0, 0]),
        )
        + chunk(b"IDAT", zlib.compress(raw))
        + chunk(b"IEND", b"")
    )
    return base64.b64encode(png).decode()


def session_rows(
    root: Path,
    image_data: str,
    mime: str,
    image_count: int = 2,
    after_count: int = 30,
):
    stamp = "2026-01-01T00:00:00.000Z"
    rows = [
        {
            "type": "session",
            "version": 3,
            "id": "kitty-redraw",
            "cwd": str(root),
            "timestamp": stamp,
        }
    ]
    parent = None

    def add(entry_id, message):
        nonlocal parent
        rows.append(
            {
                "type": "message",
                "id": entry_id,
                "parentId": parent,
                "timestamp": stamp,
                "message": message,
            }
        )
        parent = entry_id

    add(
        "u0",
        {"role": "user", "content": [{"type": "text", "text": "start"}], "timestamp": 1},
    )
    for index in range(2):
        add(
            f"a{index}",
            {
                "role": "assistant",
                "content": [{"type": "text", "text": f"before {index}"}],
                "api": "openai-completions",
                "provider": "fake",
                "model": "a",
                "usage": {
                    "input": 1,
                    "output": 1,
                    "cacheRead": 0,
                    "cacheWrite": 0,
                    "totalTokens": 2,
                    "cost": {
                        "input": 0,
                        "output": 0,
                        "cacheRead": 0,
                        "cacheWrite": 0,
                        "total": 0,
                    },
                },
                "stopReason": "stop",
                "timestamp": 2,
            },
        )
    for index in range(image_count):
        add(
            f"tc{index}",
            {
                "role": "assistant",
                "content": [
                    {
                        "type": "toolCall",
                        "id": f"call-{index}",
                        "name": "probe",
                        "arguments": {},
                    }
                ],
                "api": "openai-completions",
                "provider": "fake",
                "model": "a",
                "usage": {
                    "input": 1,
                    "output": 1,
                    "cacheRead": 0,
                    "cacheWrite": 0,
                    "totalTokens": 2,
                    "cost": {
                        "input": 0,
                        "output": 0,
                        "cacheRead": 0,
                        "cacheWrite": 0,
                        "total": 0,
                    },
                },
                "stopReason": "toolUse",
                "timestamp": 3,
            },
        )
        add(
            f"tr{index}",
            {
                "role": "toolResult",
                "toolCallId": f"call-{index}",
                "toolName": "probe",
                "content": [
                    {"type": "text", "text": f"IMAGE {index}"},
                    {"type": "image", "data": image_data, "mimeType": mime},
                ],
                "details": {},
                "isError": False,
                "timestamp": 4,
            },
        )
    for index in range(after_count):
        add(
            f"z{index}",
            {
                "role": "assistant",
                "content": [{"type": "text", "text": f"after {index}"}],
                "api": "openai-completions",
                "provider": "fake",
                "model": "a",
                "usage": {
                    "input": 1,
                    "output": 1,
                    "cacheRead": 0,
                    "cacheWrite": 0,
                    "totalTokens": 2,
                    "cost": {
                        "input": 0,
                        "output": 0,
                        "cacheRead": 0,
                        "cacheWrite": 0,
                        "total": 0,
                    },
                },
                "stopReason": "stop",
                "timestamp": 5,
            },
        )
    return rows


def command_for(exe: Path):
    if exe.suffix in (".js", ".mjs", ".cjs"):
        return ["node", str(exe)]
    return [str(exe)]


def commands(raw: bytes):
    found = []
    for match in APC_RE.finditer(raw):
        controls = match.group(1).decode("utf-8", "replace")
        payload = match.group(2) or b""
        fields = {}
        for part in controls.split(","):
            if "=" in part:
                key, value = part.split("=", 1)
                fields[key] = value
        found.append((fields, payload, match.group(0)))
    return found


def transmissions(raw: bytes):
    return [item for item in commands(raw) if item[0].get("a") == "T"]


def ids(items):
    return {item[0]["i"] for item in items if "i" in item[0]}


def invoke(
    exe: Path,
    image_data: str,
    mime: str,
    image_count: int = 2,
    after_count: int = 30,
):
    with tempfile.TemporaryDirectory(prefix="pi-kitty-redraw-") as directory:
        root = Path(directory)
        (root / "settings.json").write_text(
            json.dumps(
                {
                    "quietStartup": True,
                    "enabledModels": ["fake/a"],
                    "terminal": {
                        "images": "kitty",
                        "showImages": True,
                        "imageWidthCells": 20,
                    },
                }
            )
        )
        (root / "models.json").write_text(
            json.dumps(
                {
                    "providers": {
                        "fake": {
                            "api": "openai-completions",
                            "apiKey": "fixture",
                            "baseUrl": "http://127.0.0.1:1/v1",
                            "models": [{"id": "a"}],
                        }
                    }
                }
            )
        )
        sessions = root / "sessions"
        sessions.mkdir(parents=True)
        session = sessions / "kitty-redraw.jsonl"
        session.write_text(
            "".join(
                json.dumps(row) + "\n"
                for row in session_rows(root, image_data, mime, image_count, after_count)
            )
        )
        program, *prefix = command_for(exe)
        args = [
            *prefix,
            "--offline",
            "--tui-mode",
            "fullscreen",
            "--use-theme",
            "dark",
            "--model",
            "fake/a",
            "--session",
            str(session),
        ]
        proc = Pty(program, args, base_env(root), root, 80, 24)
        assert proc.settle(0.9, 20), f"{exe} did not settle"
        chunks = [("startup", bytes(proc.raw))]
        previous = len(proc.raw)
        for index in range(1, 41):
            proc.send(b"\x1b[<64;10;10M")
            chunks.append((f"wheel-{index}", bytes(proc.raw[previous:])))
            previous = len(proc.raw)
        proc.send(b"\x1b[H")
        chunks.append(("home", bytes(proc.raw[previous:])))
        previous = len(proc.raw)
        for index in range(2):
            proc.send(b"\x1b[6~")
            chunks.append((f"page-down-{index}", bytes(proc.raw[previous:])))
            previous = len(proc.raw)
        proc.send(b"\x1b[H")
        chunks.append(("home-again", bytes(proc.raw[previous:])))
        previous = len(proc.raw)
        proc.resize(80, 8)
        chunks.append(("resize-short", bytes(proc.raw[previous:])))
        previous = len(proc.raw)
        proc.resize(80, 24)
        chunks.append(("resize-tall", bytes(proc.raw[previous:])))
        previous = len(proc.raw)
        for index in range(3):
            proc.send(b"x")
            chunks.append((f"type-{index}", bytes(proc.raw[previous:])))
            previous = len(proc.raw)
        proc.send(b"\x7f" * 3)
        chunks.append(("backspace", bytes(proc.raw[previous:])))
        previous = len(proc.raw)
        proc.resize(100, 30)
        chunks.append(("resize", bytes(proc.raw[previous:])))
        previous = len(proc.raw)
        proc.send(b"/quit\r")
        proc.settle(0.8, 10)
        chunks.append(("quit", bytes(proc.raw[previous:])))
        proc.close()
    return chunks


def check(
    exe: Path,
    image_data: str,
    mime: str,
    expected_png: bool,
    source_height: int = 60,
):
    chunks = invoke(exe, image_data, mime)
    labels = {name: raw for name, raw in chunks}

    all_transmissions = []
    for name, raw in chunks:
        all_transmissions.extend((name, item) for item in transmissions(raw))
    image_ids = ids(item for name, item in all_transmissions if name != "quit")
    assert len(image_ids) == 2, (
        f"{exe}: expected one Kitty ID per tool result, got {image_ids}"
    )

    first_name, first = next(
        (name, raw) for name, raw in chunks if "a=T" in raw.decode("latin1")
    )
    first_cmds = commands(first)
    assert any(
        item[0].get("a") == "d" and item[0].get("d") in ("A", "a")
        for item in first_cmds
    ), f"{exe}: first image frame did not clear stale image state: {first_cmds!r}"
    before_first = b"".join(
        raw for name, raw in chunks if name in ("startup", first_name)
    )
    assert b"\x1b_Ga=d,d=A," in before_first, (
        f"{exe}: Kitty screen was not initialized with a delete-all"
    )

    if expected_png:
        payloads = [item[1] for _, item in all_transmissions]
        assert payloads, f"{exe}: no Kitty transmission"
        for payload in payloads:
            decoded = base64.b64decode(payload)
            assert decoded.startswith(b"\x89PNG\r\n\x1a\n"), (
                f"{exe}: Kitty payload is not converted PNG: {decoded[:8]!r}"
            )

    # Once uploaded, ordinary typed redraws keep the same ID and do not upload
    # the image again. The image may have been scrolled out before typing, so
    # allow no commands at all but reject a new transmission.
    for name in ("type-0", "type-1", "type-2"):
        assert not transmissions(labels[name]), (
            f"{exe}: typed repaint retransmitted an unchanged image"
        )
    placements = [
        item
        for name in ("type-0", "type-1", "type-2")
        for item in commands(labels[name])
        if item[0].get("a") == "p"
    ]
    if placements:
        assert ids(placements) <= image_ids

    # Slow scroll through a partially visible image must crop it.
    cropped = []
    for name, raw in chunks:
        if name in ("quit", "type-0", "type-1", "type-2", "backspace", "resize"):
            continue
        for item in commands(raw):
            controls = item[0]
            if controls.get("a") in ("T", "p") and (
                "y" in controls or "h" in controls or controls.get("r") == "1"
            ):
                cropped.append((name, controls, item[0].get("i")))
    assert cropped, f"{exe}: scrolling never produced a cropped Kitty placement"
    for name, controls, image_id in cropped:
        assert controls["c"] == "20", (name, controls)
        rows = int(controls["r"])
        assert 1 <= rows < 10, (name, controls)
        if "h" in controls:
            source_y = int(controls.get("y", 0))
            source_h = int(controls["h"])
            # The image is displayed in 20x10 cells, so a crop of `rows` rows
            # covers source_height*rows/10 source pixels (rounding at edges).
            assert abs(source_h - source_height * rows / 10) <= 1, (
                name,
                controls,
            )
            assert 0 <= source_y <= source_height - source_h, (name, controls)

    # A width change re-renders the image at the new width and retransmits the
    # same logical ID (Pi caches by width; the ID is owned by the component).
    before_ids = ids(
        item for name, item in all_transmissions if name not in ("resize", "quit")
    )
    resize_transmissions = transmissions(labels["resize"])
    assert resize_transmissions, f"{exe}: resize did not retransmit the image"
    assert ids(resize_transmissions) <= before_ids, (
        f"{exe}: resize allocated a new ID instead of reusing {before_ids}"
    )

    # Exiting the alternate screen removes all images, then the regular-screen
    # transcript renders a fresh component tree with new IDs.
    quit_cmds = commands(labels["quit"])
    assert any(item[0].get("a") == "d" and item[0].get("d") == "A" for item in quit_cmds), (
        f"{exe}: quitting did not delete alternate-screen images"
    )
    quit_transmissions = transmissions(labels["quit"])
    assert quit_transmissions, f"{exe}: exit transcript did not render the image"
    assert not (ids(quit_transmissions) & image_ids), (
        f"{exe}: exit transcript reused alternate-screen IDs"
    )
    print(
        f"OK {exe.name}: ids={sorted(image_ids)} "
        f"cropped={len(cropped)} resize_ids={sorted(ids(resize_transmissions))}"
    )


def png_dimensions(payload: bytes):
    data = base64.b64decode(payload)
    assert data.startswith(b"\x89PNG\r\n\x1a\n"), data[:8]
    return (int.from_bytes(data[16:20], "big"), int.from_bytes(data[20:24], "big"))


def check_conversion(exe: Path, data: str, mime: str, expected):
    chunks = invoke(exe, data, mime, image_count=1, after_count=0)
    transmitted = [
        item
        for name, raw in chunks
        if name != "quit"
        for item in transmissions(raw)
    ]
    assert transmitted, f"{exe}: no transmission for {mime}"
    dimensions = {png_dimensions(item[1]) for item in transmitted}
    assert dimensions == {expected}, (
        f"{exe}: {mime} converted to {dimensions}, expected {expected}"
    )


def main():
    arguments = [Path(value) for value in sys.argv[1:]]
    upstream = arguments[0] if arguments else DEFAULT_UPSTREAM
    rust = arguments[1] if len(arguments) > 1 else DEFAULT_RUST
    check(upstream, png_image(), "image/png", expected_png=False)
    check(rust, png_image(), "image/png", expected_png=False)
    check(upstream, GIF, "image/gif", expected_png=True, source_height=1)
    check(rust, GIF, "image/gif", expected_png=True, source_height=1)
    for exe in (upstream, rust):
        check_conversion(exe, GIF, "image/gif", (1, 1))
        check_conversion(exe, JPEG_PORTRAIT, "image/jpeg", (1, 2))


if __name__ == "__main__":
    main()
