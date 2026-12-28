"""Compile the original 5x7 font, title and public phone-only QR into GBC tiles."""
import segno

# Seven 5-bit rows per printable ASCII character, encoded with base-32 digits.
letters = """
0000000 4444404 aa00000 avava00 4fie5e4 ph248hj ciiakid 4400000 2488842 8422248
0alela0 004e400 0000048 000v000 0000044 112448g ehjlhhe 4c4444e eh1248v u11e11u
26aiv22 vggu11u 68guhhe v112488 ehhehhe ehhf12c 0440440 0440048 248g842 00v0v00
8421248 eh12404 ehntngf ehhvhhh uhhuhhu ehggghe uhhhhhu vgguggv vgguggg fhgnhhf
hhhvhhh e44444e 72222ic hicokih ggggggv hrllhhh hpljhhh ehhhhhe uhhuggg ehhhlid
uhhukih fgge11u v444444 hhhhhhe hhhhha4 hhhlllh hha4ahh hha4444 v1248gv e88888e
gg84421 e22222e 4ah0000 000000v 8400000 00e1fhf gguhhhu 00eggge 11fhhhf 00ehvge
348u888 0fhhf1e gguhhhh 40c444e 206222c gghikih c44444e 00qlllh 00uhhhh 00ehhhe
0uhhugg 0fhhf11 00mpggg 00fge1u 88u8887 00hhhhf 00hhha4 00hhlla 00ha4ah 0hhhf1e
00v248v 3448443 4444444 o44244o 00di000
""".split()
assert len(letters) == 95 and all(len(glyph) == 7 for glyph in letters)
font = []
for glyph in letters:
    font.extend(int(row, 32) << 2 for row in glyph)
    font.append(0)


def tiles(pixels):
    """GB tiles are stored one 8x8 tile at a time, most significant pixel first."""
    for y in range(0, len(pixels), 8):
        for x in range(0, len(pixels[0]), 8):
            for row in pixels[y:y + 8]:
                yield sum(int(bit) << (7 - i) for i, bit in enumerate(row[x:x + 8]))

def wordmark():
    # Hand-drawn lowercase wordmark, enlarged to the native tile grid.
    mark = [
        ".##.........................",
        ".##.........................",
        "####.##..##.#####...####....",
        ".##..##..##.##..##.##..##...",
        ".##..##..##.##..##.##..##...",
        ".##..##..##.##..##.##..##...",
        ".###..#####.#####...####....",
        ".........##.##...........###",
        "......####..##..............",
    ]
    block = [[0] * 88 for _ in range(32)]
    for y, row in enumerate(mark):
        for x, dot in enumerate(row):
            if dot == "#":
                for i in range(3):
                    for j in range(3):
                        block[2 + y*3 + i][2 + x*3 + j] = 1
    return tiles(block)

def phone_link():
    # A bare cartridge can sign the phone into the website, never the console.
    qr = segno.make_qr("https://freepi.ai/sign-in", error="M")
    rows = list(qr.matrix_iter(scale=2, border=4))
    margin = (96 - len(rows)) // 2
    image = [[0] * 96 for _ in range(96)]
    for i, row in enumerate(rows):
        image[margin + i][margin:margin + len(row)] = row
    return tiles(image)

def emit(name, data):
    values = list(data)
    print(f"static const uint8_t {name}[] = {{")
    for i in range(0, len(values), 16):
        print("    " + ", ".join(map(str, values[i:i + 16])) + ",")
    print("};")

if __name__ == "__main__":
    emit("typeface", font)
    emit("logo", wordmark())
    emit("phone_qr", phone_link())
