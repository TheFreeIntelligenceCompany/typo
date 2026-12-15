"""Assemble the read-only files for the native window, with no local HTTP server."""
from base64 import b64encode
from pathlib import Path
from shutil import copyfile
import sys

from PIL import Image, ImageDraw

source = Path(__file__).resolve().parent
out, resources = map(Path, sys.argv[1:])
ui = resources / "ui"
ui.mkdir(parents=True, exist_ok=True)
for file in ("app.js", "core.js", "link.js", "index.html", "style.css"):
    copyfile(source / file, ui / file)
copyfile(out / "binjgb.js", ui / "binjgb.js")
with (ui / "assets.js").open("w") as js:
    for name, file in (("romData", "Typo.gbc"), ("wasmData", "binjgb.wasm")):
        encoded = b64encode((out / file).read_bytes()).decode("ascii")
        js.write(f'const {name} = "{encoded}";\n')

# Pixel t and cursor from the title screen, enlarged for the Dock.
icon = Image.new("RGBA", (1024, 1024))
draw = ImageDraw.Draw(icon)
draw.rounded_rectangle((98, 98, 926, 926), radius=190, fill="#1a192f")
for y, row in enumerate((".##.....", ".##.....", "####....", ".##.....",
                         ".##.....", ".##.....", ".###....", ".....###")):
    for x, pixel in enumerate(row):
        if pixel == "#":
            u, v = 232 + x * 70, 232 + y * 70
            draw.rectangle((u, v, u + 69, v + 69), fill="#66eac1" if y == 7 else "#b8a0f8")
icon.save(resources / "Typo.icns")
