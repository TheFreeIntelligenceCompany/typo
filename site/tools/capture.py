#!/usr/bin/env python3
"""Capture real Typo TUI screens as HTML "virtual console" fragments.

Usage: capture.py TYPO_BINARY OUT_DIR   (needs `pip install pyte`)

Runs the binary in a pseudoterminal inside a throwaway HOME with a small demo
project. The model is whatever MODELS_JSON describes; the API key is read from
the environment variable named there. Tools are limited to read-only ones.
"""
import fcntl, html, json, os, pathlib, pty, re, select, signal, struct, sys, tempfile, termios, time
import pyte

BINARY, OUT = os.path.abspath(sys.argv[1]), pathlib.Path(sys.argv[2])
PROVIDER = os.environ.get("CAPTURE_PROVIDER", "morph")
MODEL = os.environ.get("CAPTURE_MODEL", "morph-dsv41flash")
KEY_ENV = os.environ.get("CAPTURE_KEY_ENV", "MORPH_API_KEY")
BASE_URL = os.environ.get("CAPTURE_BASE_URL", "https://api.morphllm.com/v1")
COLS, ROWS = 54, 30  # Narrow enough to stay legible on a phone.
# Kitty keyboard and other private sequences that pyte would print literally.
PRIVATE = re.compile(rb"\x1b\[[<>=?][0-9;:]*u|\x1b\[>[0-9;]*[a-zA-Z]|\x1b_[^\x1b]*\x1b\\|\x1b\][^\x07\x1b]*(\x07|\x1b\\)")
DEMO = {
    "README.md": "# shop\n\nTiny cart service. Run `python3 -m pytest`.\n",
    "shop/cart.py": '''def total(items, discount=0.0):
    """Sum price * quantity, then apply a fractional discount."""
    subtotal = 0
    for item in items:
        subtotal += item["price"]
    return round(subtotal * (1 - discount), 2)
''',
    "tests/test_cart.py": '''from shop.cart import total


def test_quantity():
    assert total([{"price": 4.0, "qty": 3}]) == 12.0
''',
}


def color(value, default):
    names = {"black": "#000000", "red": "#e5534b", "green": "#57ab5a", "brown": "#c69026", "blue": "#539bf5",
             "magenta": "#b083f0", "cyan": "#39c5cf", "white": "#eceae4"}
    if value == "default":
        return default
    if value in names:
        return names[value]
    if value.lower() == "606a7a":
        return "#7d8799"  # Lift the theme's faintest text to readable contrast.
    return "#" + value if re.fullmatch(r"[0-9a-fA-F]{6}", value) else default


def render(screen):
    rows = []
    for y in range(screen.lines):
        runs, last, text = [], None, ""
        for x in range(screen.columns):
            c = screen.buffer[y][x]
            fg, bg = color(c.fg, ""), color(c.bg, "")
            if c.reverse:
                fg, bg = bg or "#000000", fg or "#ECEAE4"
            if bg == "#000000":
                bg = ""
            if c.data == " " and not bg:
                fg = ""  # Unstyled blanks let empty rows collapse.
            bold = c.bold and (c.data != " " or bg)
            style = ((f"color:{fg};" if fg else "") + (f"background:{bg};" if bg else "")
                     + ("font-weight:700;" if bold else "")
                     + ("font-style:italic;" if c.italics and c.data != " " else ""))
            if style != last:
                runs.append((last, text))
                last, text = style, ""
            text += c.data
        runs.append((last, text))
        runs = [(s, t) for s, t in runs if t]
        while runs and not runs[-1][0] and not runs[-1][1].strip():
            runs.pop()
        if runs and not runs[-1][0]:
            runs[-1] = (runs[-1][0], runs[-1][1].rstrip())
        rows.append("".join(f'<span style="{s}">{html.escape(t)}</span>' if s else html.escape(t) for s, t in runs))
    # Collapse the empty middle of a fullscreen layout so shots carry no dead space.
    out, blank = [], 0
    for row in rows:
        blank = blank + 1 if not row.strip() else 0
        if blank <= 1:
            out.append(row)
    while out and not out[0].strip():
        out.pop(0)
    while out and not out[-1].strip():
        out.pop()
    return "\n".join(out)


class Session:
    def __init__(self, home, args, rows=ROWS):
        self.screen = pyte.Screen(COLS, rows)
        self.stream = pyte.ByteStream(self.screen)
        pid, fd = pty.fork()
        if pid == 0:
            os.chdir(home / "shop-demo")
            env = {"PATH": os.environ["PATH"], "HOME": str(home), "TERM": "xterm-256color", "COLORTERM": "truecolor",
                   "LANG": "en_US.UTF-8", KEY_ENV: os.environ[KEY_ENV]}
            os.execve(BINARY, [BINARY, *args], env)
        self.pid, self.fd = pid, fd
        fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, COLS, 0, 0))

    def pump(self, seconds):
        end = time.time() + seconds
        while time.time() < end:
            if select.select([self.fd], [], [], 0.1)[0]:
                try:
                    data = os.read(self.fd, 65536)
                except OSError:
                    return
                self.stream.feed(PRIVATE.sub(b"", data))

    def text(self):
        return "\n".join(self.screen.display)

    def until(self, predicate, limit=120):
        end = time.time() + limit
        while time.time() < end:
            self.pump(0.5)
            if predicate(self.text()):
                return True
        raise SystemExit("timed out; screen was:\n" + self.text())

    def send(self, keys):
        os.write(self.fd, keys.encode())

    def save(self, name, start, end):
        """Keep only the rows from the one containing `start` through the one containing `end`."""
        rows = render(self.screen).split("\n")
        plain = [html.unescape(re.sub(r"<[^>]+>", "", row)) for row in rows]
        first = next(i for i, row in enumerate(plain) if start in row)
        last = next(i for i in range(first, len(plain)) if end in plain[i])
        (OUT / f"{name}.html").write_text("\n".join(rows[first:last + 1]) + "\n")
        print(f"===== {name} =====\n" + "\n".join(l.rstrip() for l in self.screen.display if l.strip()))

    def close(self):
        os.kill(self.pid, signal.SIGKILL)
        os.waitpid(self.pid, 0)


with tempfile.TemporaryDirectory(prefix="t-", dir="/private/tmp" if sys.platform == "darwin" else None) as tmp:
    home = pathlib.Path(tmp).resolve()
    for name, content in DEMO.items():
        path = home / "shop-demo" / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)
    agent = home / ".typo/agent"
    agent.mkdir(parents=True)
    (agent / "models.json").write_text(json.dumps({"providers": {PROVIDER: {
        "api": "openai-completions", "baseUrl": BASE_URL, "apiKey": "$" + KEY_ENV, "models": [{"id": MODEL}]}}}))
    (agent / "settings.json").write_text(json.dumps({
        "theme": "obsidian", "hideThinkingBlock": True, "lastChangelogVersion": "1.0.0", "defaultProvider": PROVIDER, "defaultModel": MODEL}))
    OUT.mkdir(parents=True, exist_ok=True)
    base = ["--offline", "--tools", "read,grep,find,ls", "--no-extensions", "--no-subagents"]

    s = Session(home, base, rows=40)
    s.pump(3)
    s.send("Why does tests/test_cart.py fail? Read it and shop/cart.py, then answer in one sentence.\r")
    s.pump(4)
    s.until(lambda t: "tok/s" in t)
    s.pump(1)
    s.save("session", "❯", "tok/s")
    s.close()
