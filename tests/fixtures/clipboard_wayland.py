"""Exercise Wayland image and text paste through the Linux terminal editor."""
import base64
import os
import pathlib
import sys
import tempfile
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "reference"))
from pty_cells import Pty, base_env

with tempfile.TemporaryDirectory(prefix="piclip-", dir="/tmp") as tmp:
    root = pathlib.Path(tmp)
    image = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")
    (root / "image").write_bytes(image)
    (root / "offer").write_text("text/plain")
    wl = root / "wl-paste"
    wl.write_text(f"""#!{sys.executable}
import sys, pathlib
root = pathlib.Path({tmp!r})
args = sys.argv[1:]
if args == ['--list-types']: print((root / 'offer').read_text())
elif args == ['--type', 'image/png', '--no-newline']: sys.stdout.buffer.write((root / 'image').read_bytes())
elif args == ['--no-newline', '--type', 'text']: sys.stdout.write('clipboard text')
else: sys.exit(1)
""")
    wl.chmod(0o700)
    env = base_env(root, {"OPENROUTER_API_KEY": "fixture", "TMPDIR": tmp,
                          "PATH": tmp + os.pathsep + os.environ["PATH"], "WAYLAND_DISPLAY": "fixture"})
    for name in ("WSL_DISTRO_NAME", "WSL_INTEROP", "WSLENV", "TERMUX_VERSION"):
        env.pop(name, None)
    pty = Pty(sys.argv[1], ["--no-session"], env, tmp)

    def wait_for(text):
        deadline = time.monotonic() + 12
        while True:
            screen = "\n".join(row["text"] for row in pty.screen.all_rows())
            if text in screen:
                return
            assert time.monotonic() < deadline, (text, screen)
            pty.read_some(0.05)

    try:
        wait_for("0.0%/")  # the footer is drawn
        pty.send(b"draft ")
        pty.send(b"\x16")
        wait_for("draft clipboard text")
        (root / "offer").write_text("image/png")
        pty.send(b"\x15")
        pty.send(b"\x16")
        wait_for("pasted-images/paste-")
        output, = root.glob("pasted-images/paste-*.png")
        wait_for(output.name)
        assert output.read_bytes() == image
    finally:
        pty.close()
