"""Drive the real macOS clipboard readers on a private AppKit pasteboard."""
import base64
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import time
import uuid

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "reference"))
from pty_cells import Pty, base_env

PNG = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
)
name = "typo-test-" + uuid.uuid4().hex
board = "$.NSPasteboard.pasteboardWithName(" + json.dumps(name) + ")"


def appkit(script):
    subprocess.run(
        ["/usr/bin/osascript", "-l", "JavaScript", "-e",
         "ObjC.import('AppKit'); const pb = " + board + ";\n" + script],
        check=True, capture_output=True,
    )


# A process outside the desktop login session (SSH, launchd background) has no
# pasteboard server at all. This probe does not involve typo.
try:
    appkit("pb.clearContents; pb.setStringForType('probe', $.NSPasteboardTypeString)")
except subprocess.CalledProcessError as error:
    print("SKIPPED clipboard_image: the macOS pasteboard is unreachable from this session:",
          error.stderr.decode(errors="replace").strip(), file=sys.stderr)
    sys.exit(0)

with tempfile.TemporaryDirectory(dir="/tmp", prefix="piclip-") as tmp:
    root = pathlib.Path(tmp)
    (root / "settings.json").write_text("{}")
    # Redirect just the pasteboard lookup. AppKit executes the runtime's exact
    # script with its original language and arguments. Keep error injection
    # separate so a real ObjC bridge failure fails the positive scenarios.
    osascript = root / "osascript"
    osascript.write_text(f"""#!{sys.executable}
import os, pathlib, sys
args = sys.argv[1:]
assert '$.NSPasteboard.generalPasteboard' in args[-1]
if 'stringForType($.NSPasteboardTypeString)' in args[-1]:
    pathlib.Path({str(root / 'text-read')!r}).touch()
if pathlib.Path({str(root / 'fail')!r}).exists() and 'public.png' in args[-1]:
    sys.exit(1)
args[-1] = args[-1].replace('$.NSPasteboard.generalPasteboard', {board!r})
os.execv('/usr/bin/osascript', ['osascript', *args])
""")
    osascript.chmod(0o700)
    env = base_env(root, {"OPENROUTER_API_KEY": "fixture", "TMPDIR": tmp,
                          "PATH": str(root) + os.pathsep + os.environ["PATH"]})
    pty = Pty(sys.argv[1], ["--no-session"], env, tmp)

    def screen():
        return "\n".join(row["text"] for row in pty.screen.all_rows())

    def wait_for(condition, message):
        deadline = time.monotonic() + 12
        while not condition():
            assert time.monotonic() < deadline, (message, screen())
            pty.read_some(0.05)

    try:
        appkit("pb.clearContents; pb.setStringForType('clipboard text', $.NSPasteboardTypeString)")
        wait_for(lambda: "(auto-compact)" in screen(), "editor startup")
        pty.send(b"draft ")
        pty.send(b"\x16")
        wait_for(lambda: "draft clipboard text" in screen(), "text fallback")

        (root / "text-read").unlink()
        (root / "fail").touch()
        pty.send(b"\x16")
        wait_for(lambda: b"Failed to paste from clipboard: Native clipboard operation failed" in pty.raw,
                 "native error")
        wait_for(lambda: "draft clipboard text" in screen(), "draft restored after error repaint")
        assert not (root / "text-read").exists(), "text fallback ran after an image error"
        (root / "fail").unlink()

        (root / "input.png").write_bytes(PNG)
        load_png = "$.NSData.dataWithContentsOfFile(" + json.dumps(str(root / "input.png")) + ")"
        for mime, data in (("public.png", load_png),
                           ("public.tiff", "$.NSBitmapImageRep.imageRepWithData(" + load_png + ").TIFFRepresentation")):
            appkit("pb.clearContents; if (!pb.setDataForType(" + data + ", '" + mime + "')) throw Error('seed image')")
            pty.send(b"\x15")
            files = set(root.glob("pasted-images/paste-*.png"))
            pty.send(b"\x16")
            wait_for(lambda: bool(set(root.glob("pasted-images/paste-*.png")) - files), mime)
            path, = set(root.glob("pasted-images/paste-*.png")) - files
            # A long path wraps, and each wrapped row is indented by one space.
            wait_for(lambda: path.name in screen().replace("\n ", ""), "inserted image path")
            result = path.read_bytes()
            if mime == "public.png":
                assert result == PNG
            else:
                assert result.startswith(b"\x89PNG\r\n\x1a\n")

        appkit("pb.clearContents; pb.writeObjects($.NSArray.arrayWithObject($.NSURL.fileURLWithPath('/tmp/My File.png')))")
        pty.send(b"\x15")
        pty.send(b"!echo ")
        pty.send(b"\x16")
        wait_for(lambda: "!echo '/tmp/My File.png'" in screen(), "quoted file URL")

        appkit(r"pb.clearContents; pb.writeObjects($.NSArray.arrayWithObject($.NSURL.fileURLWithPath('/tmp/bad\nname')))")
        pty.send(b"\x16")
        wait_for(lambda: b"Clipboard file path contains control characters" in pty.raw, "embedded newline")
        wait_for(lambda: "!echo '/tmp/My File.png'" in screen(), "draft restored after invalid path")
    finally:
        pty.close()
        appkit("pb.releaseGlobally")
