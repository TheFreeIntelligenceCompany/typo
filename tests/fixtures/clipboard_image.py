"""Drive app.clipboard.pasteImage through the public TUI on a real PTY.

macOS-native helpers are replaced with fixture scripts on PATH so the test
never reads or writes the developer's actual clipboard.
"""
import base64
import json
import os
import pathlib
import sys
import tempfile
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "reference"))
from pty_cells import Pty, base_env

PNG = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
)

with tempfile.TemporaryDirectory() as tmp:
    root = pathlib.Path(tmp)
    (root / "settings.json").write_text(json.dumps({}))
    (root / "mode").write_text("text")
    (root / "text").write_text("clipboard text")
    (root / "file-path").write_text("/tmp/My File.png")

    osascript = root / "osascript"
    osascript.write_text(f"""#!{sys.executable}
import pathlib, re, sys
root = pathlib.Path({str(root)!r})
script = sys.argv[-1]
mode = (root / "mode").read_text().strip()
if "readObjectsForClassesOptions" in script:
    path = root / "file-path"
    print(path.read_text() if mode == "path" else "PI_CLIPBOARD_NO_FILES")
elif "writeToFileAtomically" in script:
    if mode == "error":
        sys.exit(1)
    if mode != "image":
        print("empty")
        sys.exit(0)
    encoded = re.search(r'writeToFileAtomically\\("((?:[^"\\\\]|\\\\.)*)"', script).group(1)
    target = pathlib.Path(bytes(encoded, "utf-8").decode("unicode_escape"))
    target.write_bytes(bytes.fromhex({PNG.hex()!r}))
    print("ok")
else:
    sys.exit(1)
""")
    osascript.chmod(0o700)
    pbpaste = root / "pbpaste"
    pbpaste.write_text(f"""#!{sys.executable}
import pathlib, sys
sys.stdout.write((pathlib.Path({str(root)!r}) / "text").read_text())
""")
    pbpaste.chmod(0o700)

    env = base_env(root, {"OPENROUTER_API_KEY": "fixture", "PATH": str(root) + os.pathsep + os.environ["PATH"]})
    pty = Pty(sys.argv[1], ["--no-session"], env, tmp)

    def view():
        return "\n".join(row["text"] for row in pty.screen.all_rows())

    def wait_for(text, timeout=30):
        deadline = time.monotonic() + timeout
        while text not in view():
            assert time.monotonic() < deadline, view()
            pty.read_some(0.05)
        return view()

    try:
        assert pty.settle(), pty.screen.all_rows()
        wait_for("(auto)")

        pty.send(b"draft ")
        pty.send(b"\x16")
        screen = wait_for("draft clipboard text")
        assert (root / "text").read_text() == "clipboard text"

        (root / "mode").write_text("error")
        pty.send(b"\x16")
        error = bytes(pty.raw)
        assert b"Failed to paste from clipboard: Native clipboard operation failed" in error, error[-2000:]
        screen = wait_for("draft clipboard text")
        assert "draft clipboard text" in screen, screen
        assert not any("pi-clipboard-" in row["text"] for row in pty.screen.all_rows())

        (root / "mode").write_text("image")
        pty.send(b"\x16")
        screen = wait_for("pi-clipboard-")
        assert ".png" in screen, screen

        pty.send(b"\x15")
        pty.send(b"!echo ")
        (root / "mode").write_text("path")
        pty.send(b"\x16")
        screen = wait_for("!echo '/tmp/My File.png'")
        assert "!echo '/tmp/My File.png'" in screen, screen
    finally:
        pty.close()
