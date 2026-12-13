"""Check a QR from the actual LCD buffer. Only the public phone link is saved."""
from pathlib import Path
import subprocess
import sys

from PIL import Image
import zxingcpp

out = Path(sys.argv[1]) if len(sys.argv) > 1 else Path("target/chromatic")
links = {"phone": "sign-in", "terms": "terms", "privacy": "privacy"}
for name in ("home", "phone", "help", "attached", "review", "cost", "consent", "terms", "privacy", *sys.argv[2:]):
    frame = Image.frombytes("RGBA", (160, 144), (out / (name + ".rgba")).read_bytes())
    if name in links:
        symbol = zxingcpp.read_barcode(frame.convert("RGB"))
        if not symbol or symbol.text != "https://freepi.ai/" + links[name]:
            raise SystemExit(f"Could not decode the {name} QR on the original LCD")
    frame.resize((640, 576), Image.Resampling.NEAREST).save(out / (name + ".png"))
print("Decoded all three public FreePi URLs directly from the 160 x 144 LCD")

# This public URL requires the same QR version as a Web Connect approval URL.
# Use it to exercise the largest tiles without creating or storing a login.
url = b"https://developers.openai.com/blog/build-a-game-with-modretro-chromatic/"
tiles = subprocess.check_output([out / "check-media", "qr"], input=url)
assert len(tiles) == 1152
rows = bytes(tiles[(y // 8 * 12 + x) * 8 + y % 8] ^ 255 for y in range(96) for x in range(12))
symbol = zxingcpp.read_barcode(Image.frombytes("1", (96, 96), rows).convert("L"))
assert symbol and symbol.bytes == url, "The native renderer lost the longer QR payload"
print("Decoded a 72-byte public link with the native QR renderer")
