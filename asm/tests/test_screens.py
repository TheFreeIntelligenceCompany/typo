"""Module "screens": Markdown and themes. One saved session with many answers is opened by
both programs in tmux, and every answer must look the same, colours included."""
import json
import os
import random
import re
import time

from support import ASM, RUST, TYPO, Skip, same

SESSION_ID = "0197aaaa-0000-7000-8000-000000000001"
STAMP = "2026-01-01T00:00:00.000Z"
ESCAPES = re.compile(r"\x1b\[[0-9;:]*m|\x1b\]8;[^\x1b\x07]*(\x1b\\|\x07)")

SAMPLES = {
    "paragraphs": "Hello **bold** and *italic* and ***both*** and `code` here.\nsecond line\\\nthird  \nfourth\n\nAnother.",
    "headings": "# One\n## Two *em* `c`\n### Three ##\nSetext\n===\n\nLower\n---\ntext",
    "rules": "above\n\n---\n\n***\n___\nbelow",
    "bullets": "- one\n- two\n  - nested\n    - deeper\n- three\n\nafter",
    "numbers": "3. three\n4. four\n\n1) one\n9. two",
    "loose": "- one\n\n- two\n\n  more of two\n- three\n\ntext\n\n- tight\n- list",
    "tasks": "- [ ] open\n- [x] done\n-\n- [X] also",
    "item_blocks": "- a\n\n  ```\n  code\n  ```\n- b\n\n  > quoted\n- c\n  # head",
    "quotes": "> quote **bold** text\n> more\n>\n> second\n> > nested\n\nafter\n> lazy\ncontinuation",
    "quote_blocks": "> # head\n> - item\n> - item\n>\n> ```\n> code\n> ```",
    "fence": "```sh\necho hi\n\n  indented *not*\n```\ntext\n~~~\n```\n~~~",
    "indented": "text\n\n    code\n    more\n\n\nafter",
    "unclosed": "a\n\n```py\nprint(1)\n``",
    "links": "[a](http://x.io) <http://y.io> bare https://z.io/a_(b). [t](http://t.io \"title\") ![img](p.png)",
    "autolinks": "mail me@example.com, <foo@bar.org>; see (https://example.com/a?b=1&c=2), ok",
    "references": "[one][r] and [r][] and [r] and [no][missing]\n\n[r]: http://ref.io 'T'",
    "emphasis": "a_b_c *a **b** c* **a *b* c** _x_ __y__ ~~gone~~ ~one~ ~~~three~~~ * not * em",
    "code_spans": "`` a ` b `` ` x ` ``` y ``` `unmatched and `a\nb`",
    "escapes": "\\*not\\* \\# \\a &amp; &lt; &copy; &#65; &#x42; &bogus; A&B",
    "html": "a <br> b <span x=\"1\">c</span> <!-- n --> d < e\n\n<div>\n  block\n</div>\n\nend",
    "math": "costs $5 and $10, $HOME$x and `$y$`",
    "table": "| a | bb | c |\n|:--|:-:|--:|\n| 1 | **2** | `3` |\n| long cell with many words that must wrap around because it is too long | x | y\\|z |\n| short |",
    "table_wide": "| head one | head two | head three | head four | head five |\n|---|---|---|---|---|\n| aaaaaaaaaaaaaaaaaaaaaaaa | bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb | c | 漢字漢字漢字漢字漢字 | e e e e e e |",
    "table_context": "before\n| h |\n| - |\n| v |\n- item\n\n  | a | b |\n  |---|---|\n  | 1 | 2 |\n\n> | q |\n> |---|\n> | r |",
    "wrap": "A very long paragraph with **bold text that goes on and on and on past the right edge** and then `inline code that is also long enough to wrap onto another row` and a [link with a long label indeed](http://example.com/a/very/long/path/that/never/ends/until/here) " + "word " * 20 + "x" * 150,
    "wrap_nested": "- " + "item words " * 15 + "\n  - " + "nested words " * 15 + "\n> " + "quoted words " * 15 + "\n> - " + "both " * 30,
    "cjk": "漢字かな交じり文" * 8 + " and 한글 텍스트 " * 6 + "👨‍👩‍👧 🇺🇸 é " * 10,
    "controls": "a\tb \u202eback\u202c z\r\nnext",
    "empty_blocks": ">\n\ntext\n\n```\n```\n\n-\n\n#\nend",
    "deep": "> > > > > > deep quote\n\n- - - - - - - - - - deep list x",
}


def entry(kind, at, parent, message):
    return {"type": "message", "id": f"{kind}{at:07d}", "parentId": parent, "timestamp": STAMP, "message": message}


def session(case, texts):
    lines = [{"type": "session", "version": 3, "id": SESSION_ID, "timestamp": STAMP, "cwd": case.work}]
    parent = None
    nothing = {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0, "totalTokens": 0,
               "cost": {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0, "total": 0}}
    for at, text in enumerate(texts):
        asked = entry("u", at, parent, {"role": "user", "content": f"q{at}.", "timestamp": 0})
        answer = entry("a", at, asked["id"], {
            "role": "assistant", "content": [{"type": "text", "text": text}], "api": "openai-completions",
            "provider": "x", "model": "m", "usage": nothing, "stopReason": "stop", "timestamp": 0})
        lines += [asked, answer]
        parent = answer["id"]
    return "".join(json.dumps(line) + "\n" for line in lines) + json.dumps(
        entry("z", 0, parent, {"role": "user", "content": "qend.", "timestamp": 0})) + "\n"


def bare(line):
    return ESCAPES.sub("", line)


def answers(case, program, path, count, columns, env):
    pane = case.terminal(f"{env} {program} --session {path}; sleep 60", columns, 2000)
    end = time.monotonic() + 30
    while True:
        lines = case.screen(pane, "-e").split("\n")
        plain = [bare(line) for line in lines]
        if any("qend." in line for line in plain) and any(
                line.startswith("─") for line in plain[next(i for i, x in enumerate(plain) if "qend." in x):]):
            break
        assert time.monotonic() < end, "\n".join(plain[:60])
        time.sleep(0.1)
    marks = {}
    for i, line in enumerate(plain):
        found = re.search(r"❯ q(\d+|end)\.", line)
        if found:
            marks.setdefault(found.group(1), i)
    out = []
    for at in range(count):
        rows = lines[marks[str(at)] + 1:marks[str(at + 1) if at + 1 < count else "end"]]
        while rows and not bare(rows[0]).strip():
            rows.pop(0)
        while rows and not bare(rows[-1]).strip():
            rows.pop()
        # tmux keeps the colours across rows: give each row the state it starts in
        out.append(cells(rows))
    return out


def cells(rows):
    """Each row as a list of (character, attributes), trailing blanks without a background dropped."""
    out = []
    state = {"fg": None, "bg": None, "set": set()}
    for row in rows:
        shown = []
        for found in re.finditer(r"\x1b\[([0-9;:]*)m|\x1b\]8;[^\x1b\x07]*(?:\x1b\\|\x07)|(.)", row, re.S):
            if found.group(2) is not None:
                shown.append((found.group(2), state["fg"], state["bg"], "".join(sorted(state["set"]))))
            elif found.group(1) is not None:
                sgr(state, found.group(1))
        while shown and shown[-1][0] == " " and shown[-1][2] is None:
            shown.pop()
        out.append(shown)
    return out


def sgr(state, text):
    codes = [int(x or 0) for x in text.split(";")] if text else [0]
    on = {1: "1", 2: "2", 3: "3", 4: "4", 7: "7", 9: "9"}
    off = {22: "12", 23: "3", 24: "4", 27: "7", 29: "9"}
    while codes:
        code = codes.pop(0)
        if code == 0:
            state.update(fg=None, bg=None, set=set())
        elif code in on:
            state["set"].add(on[code])
        elif code in off:
            state["set"] -= set(off[code])
        elif code in (38, 48):
            kind = codes.pop(0)
            value = (kind, *[codes.pop(0) for _ in range(1 if kind == 5 else 3)])
            state["fg" if code == 38 else "bg"] = value
        elif code == 39:
            state["fg"] = None
        elif code == 49:
            state["bg"] = None
        elif 30 <= code <= 37 or 90 <= code <= 97:
            state["fg"] = (code,)
        elif 40 <= code <= 47 or 100 <= code <= 107:
            state["bg"] = (code,)


def text_of(rows):
    return "\n".join("".join(c[0] for c in row) for row in rows)


def compare(case, names, settings, columns=80, env=""):
    if not os.path.exists(RUST):
        raise Skip(f"no Rust reference at {RUST}")
    os.makedirs(f"{case.home}/.typo/agent", exist_ok=True)
    with open(f"{case.home}/.typo/agent/settings.json", "w") as file:
        json.dump({"tuiMode": "regular", "freeModeAtStartup": False, "permissionMode": "unrestricted",
                   **settings}, file)
    path = case.write("session.jsonl", session(case, [SAMPLES[name] for name in names]))
    original = open(path, "rb").read()
    ours = answers(case, TYPO, path, len(names), columns, env)
    with open(path, "wb") as file:
        file.write(original)
    theirs = answers(case, RUST, path, len(names), columns, env)
    assert sum(map(bool, theirs)) * 2 > len(names), "the reference showed no answers"
    wrong = []
    for name, a, b in zip(names, ours, theirs):
        if a != b:
            at = next((i for i in range(min(len(a), len(b))) if a[i] != b[i]), min(len(a), len(b)))
            wrong.append(f"--- {name}, first differing row {at}\nasm:\n{text_of(a)}\nrust:\n{text_of(b)}\n"
                         f"asm row  {a[at] if at < len(a) else None}\nrust row {b[at] if at < len(b) else None}")
    assert not wrong, f"{len(wrong)} of {len(names)} differ\n" + "\n".join(wrong[:6]) + "\n" + " ".join(
        w.split(",")[0][4:] for w in wrong)


def test_markdown_dark(case):
    compare(case, list(SAMPLES), {"theme": "dark"})


def test_markdown_narrow(case):
    compare(case, list(SAMPLES), {"theme": "dark"}, columns=34)


def test_markdown_very_narrow(case):
    compare(case, list(SAMPLES), {"theme": "dark"}, columns=14)


def test_theme_colours(case):
    names = ["headings", "links", "fence", "table", "quotes", "bullets", "rules"]
    for i, theme in enumerate(["light", "obsidian", "ember", "nord", "paper", "freepi", "freepi-day", "system"]):
        compare_in(case, names, {"theme": theme}, f"t{i}")


def test_theme_variants(case):
    names = ["headings", "links", "fence", "table"]
    compare_in(case, names, {}, "v0")
    compare_in(case, names, {"theme": "light/dark"}, "v1", env="COLORFGBG='0;15'")
    compare_in(case, names, {"theme": "light/dark"}, "v2", env="COLORFGBG='15;0'")
    compare_in(case, names, {"theme": "dark", "colorBlindFriendly": True}, "v3")
    compare_in(case, names, {"theme": "nord"}, "v4", env="COLORTERM=truecolor")


def compare_in(case, names, settings, label, **options):
    try:
        compare(case, names, settings, **options)
    except AssertionError as error:
        raise AssertionError(f"[{label} {settings} {options}] {error}") from None


DRAW = f"{ASM}/build/screens"


def draw(case, text, columns=80, timeout=20):
    result = case.run(DRAW, str(columns), input=text, timeout=timeout)
    same(result.code, 0, f"columns {columns}, input {text[:200]!r}: {result!r}"[:600])
    return result.out


def test_markdown_random_bytes(case):
    """No crash whatever arrives, at any width; the same input draws the same rows."""
    pieces = [b"*", b"_", b"~~", b"`", b"```", b"[", b"]", b"(", b")", b"<", b">", b"#", b"- ", b"1. ", b"|", b"\\",
              b"!", b"&", b"#x41;", b"http://x.io", b"@", b" ", b"    ", b"\n", b"\n\n", b"$", b"$$", b"\\[", b"<!--",
              b"-->", b"<div>", b"[r]: u", b"|---|", b"\x1b[31m", b"\x1b", b"\x00", b"\xff", b"\xe2\x80", b"\xf0\x9f",
              "漢".encode(), "é".encode(), "‍".encode(), b"\t", b"\r", b"=", b"-", b"a", b"word "]
    chance = random.Random(7)
    for round in range(1500):
        text = b"".join(chance.choice(pieces) for _ in range(chance.randint(0, 60)))
        columns = chance.choice([1, 2, 3, 5, 14, 40, 80, 500])
        out = draw(case, text, columns)
        if round % 100 == 0:
            same(draw(case, text, columns), out, "drawn twice")


def test_markdown_large_and_deep(case):
    """Long runs and deep nesting end in bounded time."""
    n = 20000
    for text in [">" * n + " x", "- " * n + "x", "[" * n + "]" * n, "*a " * n, "a* " * n, "**" * n + "x",
                 "`" * n, "` " * n, "<" * n, "&" * n, "http://a.io/p," * 5000, "$x " * n, "\\[" * n,
                 "|" * 3000 + "\n" + "|-" * 3000 + "|\n" + "|" * 3000, "> - " * 3000, "x" * 200000,
                 "[a]: b\n" * 3000 + "[a]\n" * 100, "# h\n\n" * 5000, "![" * n, "[x](" * n]:
        draw(case, text, 80, timeout=20)


def typed(case, program, keys, want):
    """Press keys in a new interface; wait until a row of the screen reads as wanted."""
    pane = case.terminal(f"{program}; sleep 60", 80, 24)
    case.wait_screen(pane, "─────")
    time.sleep(0.5)
    for key in keys:
        case.tmux("send-keys", "-t", pane, "-l", key[1:]) if key.startswith("=") else case.tmux("send-keys", "-t", pane, key)
        time.sleep(0.1)
    end = time.monotonic() + 10
    while True:
        rows = [row.strip(" ❯│>") for row in case.screen(pane).split("\n")]
        if want in rows:
            return
        assert time.monotonic() < end, f"{program}: no row {want!r} in\n" + case.screen(pane)
        time.sleep(0.1)


def test_keybindings(case):
    os.makedirs(f"{case.home}/.typo/agent", exist_ok=True)
    with open(f"{case.home}/.typo/agent/settings.json", "w") as file:
        json.dump({"tuiMode": "regular", "freeModeAtStartup": False, "permissionMode": "unrestricted"}, file)
    with open(f"{case.home}/.typo/agent/keybindings.json", "w") as file:
        json.dump({"tui.editor.cursorLineStart": "ctrl+y", "tui.editor.yank": [],
                   "deleteToLineEnd": ["ctrl+q", "alt+k"], "tui.editor.deleteWordBackward": 5,
                   "app.clear": "f"}, file)
    programs = [TYPO] + ([RUST] if os.path.exists(RUST) else [])
    for program in programs:
        # ctrl+y goes to the start; ctrl+k is moved away; ctrl+q cuts; a wrong value keeps ctrl+w
        typed(case, program, ["=one two", "C-y", "=X", "C-k", "=Y"], "XYone two")
        typed(case, program, ["=one two", "C-y", "=a", "C-q", "=b"], "ab")
        typed(case, program, ["=one two", "C-w", "=z"], "one z")
        # a moved action loses its other default keys too
        typed(case, program, ["=one", "C-a", "=b"], "oneb")
