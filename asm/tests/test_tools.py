"""The built-in tools: read, write, edit, bash, grep, find and ls.

The same calls run in the assembly build (through build/tools) and in the Rust executable
(`typo mcp serve`), on the same freshly made folder; texts, error flags, diffs and the files
left behind must be equal."""
import json
import os
import random
import re
import select
import shutil
import stat
import subprocess
import time

from support import ASM, RUST, Skip, same

TOOLS = f"{ASM}/build/tools"


def asm(case, calls, settings=None, env=None, timeout=90, cwd=None, **extra):
    """Run calls ((name, args) or full call objects); returns (finals by index, all lines)."""
    calls = [c if isinstance(c, dict) else {"name": c[0], "args": c[1]} for c in calls]
    request = {"cwd": cwd or case.work, "calls": calls, "sequential": True, **extra}
    if settings is not None:
        request["settings"] = settings
    done = case.run(TOOLS, input=json.dumps(request), env=env, timeout=timeout)
    assert done.code == 0, done
    lines = [json.loads(line) for line in done.out.decode().split("\n") if line]
    finals = {line["done"]: line for line in lines if "done" in line}
    assert sorted(finals) == list(range(len(calls))), done
    return [finals[i] for i in range(len(calls))], lines


def text(final):
    return final["result"]["content"][0]["text"]


class Rust:
    """`typo mcp serve`, one call at a time."""

    def __init__(self, case, env=None):
        if not os.path.exists(RUST):
            raise Skip(f"no Rust reference at {RUST}")
        self.process = case.start(RUST, "mcp", "serve", "--permission-mode", "unrestricted", env=env)
        self.id = 0
        self.ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                                "clientInfo": {"name": "test", "version": "1"}})

    def ask(self, method, params):
        self.id += 1
        request = {"jsonrpc": "2.0", "id": self.id, "method": method, "params": params}
        self.process.stdin.write((json.dumps(request) + "\n").encode())
        self.process.stdin.flush()
        buffer = getattr(self, "buffer", b"")
        end = time.monotonic() + 60
        while True:
            while b"\n" in buffer:
                line, buffer = buffer.split(b"\n", 1)
                reply = json.loads(line)
                if reply.get("id") == self.id:
                    self.buffer = buffer
                    return reply
            assert select.select([self.process.stdout], [], [], end - time.monotonic())[0], "no reply"
            piece = os.read(self.process.stdout.fileno(), 65536)
            assert piece, "the Rust server ended"
            buffer += piece

    def call(self, name, args):
        reply = self.ask("tools/call", {"name": name, "arguments": args})
        if "error" in reply:
            return {"isError": True, "text": reply["error"]["message"], "details": None}
        result = reply["result"]
        return {"isError": bool(result.get("isError")), "text": result["content"][0]["text"],
                "details": result.get("structuredContent")}


def tree(root):
    """Every file below a folder with its bytes and kind."""
    found = {}
    for folder, folders, files in os.walk(root):
        for name in folders + files:
            path = os.path.join(folder, name)
            info = os.lstat(path)
            content = None
            if stat.S_ISREG(info.st_mode):
                with open(path, "rb") as file:
                    content = file.read()
            found[os.path.relpath(path, root)] = (stat.S_IFMT(info.st_mode), content)
    return found


def fresh(case, make):
    shutil.rmtree(case.work, ignore_errors=True)
    os.mkdir(case.work)
    make(case)


def compare(case, make, calls, normalize=lambda s: s, details=True, env=None):
    """Both programs make the same calls on the same folder; returns the assembly results."""
    fresh(case, make)
    rust = Rust(case, env=env)
    expected = [rust.call(name, args) for name, args in calls]
    expected_files = tree(case.work)
    rust.process.stdin.close()
    fresh(case, make)
    finals, _ = asm(case, calls, env=env)
    for (name, args), want, got in zip(calls, expected, finals):
        what = f"{name} {json.dumps(args)[:300]}"
        same(normalize(text(got)), normalize(want["text"]), what)
        same(got["isError"], want["isError"], what + " isError")
        if details and want["details"] and name == "edit":
            same(got["result"].get("details"), want["details"], what + " details")
    same(tree(case.work), expected_files, "files afterwards")
    return finals


def nothing(case):
    pass


# -- read ---------------------------------------------------------------------

def read_files(case):
    case.write("plain.txt", "one\ntwo\nthree\n")
    case.write("noeol.txt", "one\ntwo")
    case.write("empty.txt", "")
    case.write("newline.txt", "\n")
    case.write("crlf.txt", "a\r\nb\r\n")
    case.write("bom.txt", b"\xef\xbb\xbfhello\n")
    case.write("bad.bin", b"a\xff\xfeb\x00c\xc3(\xe2\x82\nend \xf0\x90\x8d")
    case.write("many.txt", "".join(f"line {i}\n" for i in range(5000)))
    case.write("wide.txt", "".join("x" * 1000 + f" {i}\n" for i in range(200)))
    case.write("long.txt", "y" * 60000 + "\nsecond\n")
    case.write("huge-line.txt", "z" * 2_000_000)
    case.write("exact.txt", "a" * 51200)
    case.write("over.txt", "a" * 51201)
    case.write("lines2000.txt", "q\n" * 2000)
    case.write("lines2001.txt", "q\n" * 2001)
    case.write("dir/in.txt", "inside")
    case.write("Bob\u2019s file.txt", "curly")
    case.write("Screenshot 1 at 2.00\u202fPM.txt", "shot")
    case.write("cafe\u0301.txt", "decomposed")
    case.write("@at.txt", "literal at")
    case.write("a\u00a0b.txt", "nbsp")
    os.mkfifo(case.path("pipe"))
    os.symlink("plain.txt", case.path("link"))
    os.symlink("nowhere", case.path("dangling"))


def test_read(case):
    names = ["plain.txt", "noeol.txt", "empty.txt", "newline.txt", "crlf.txt", "bom.txt", "bad.bin",
             "many.txt", "wide.txt", "long.txt", "huge-line.txt", "exact.txt", "over.txt",
             "lines2000.txt", "lines2001.txt", "dir", "missing", "dir/in.txt/x", "Bob's file.txt",
             "Screenshot 1 at 2.00 PM.txt", "caf\u00e9.txt", "@at.txt", "@plain.txt", "a b.txt",
             "a\u00a0b.txt", "pipe", "link", "dangling", "/dev/null", "./dir/../plain.txt",
             "/proc/version", "x" * 300, "plain.txt/", ""]
    calls = [("read", {"path": name}) for name in names]
    calls += [("read", {"path": case.work + "/plain.txt"})]
    compare(case, read_files, calls)


def test_read_ranges(case):
    calls = []
    for name in ("plain.txt", "noeol.txt", "empty.txt", "many.txt", "wide.txt", "long.txt"):
        for offset, limit in [(0, None), (1, 1), (2, None), (3, 5), (4, None), (5, None), (100, 10),
                              (2, 0), (-3, None), (1, -1), (2, -1), (None, -100), (1.5, 1), (1, 1.5),
                              (2.5, None), (4999, 3000), (5001, None), (1, 2000), (1, 2001),
                              (1e300, None), (None, 1e300), ("2", "3")]:
            args = {"path": name}
            if offset is not None:
                args["offset"] = offset
            if limit is not None:
                args["limit"] = limit
            calls.append(("read", args))
    compare(case, read_files, calls)


def test_arguments(case):
    """Bad arguments are refused with the same words."""
    calls = [("read", {}), ("read", {"path": 5}), ("read", {"path": None}), ("read", {"path": []}),
             ("read", {"path": "plain.txt", "offset": "x"}), ("read", {"path": "plain.txt", "limit": {}}),
             ("write", {}), ("write", {"path": "a"}), ("write", {"content": "a"}),
             ("write", {"path": "a", "content": {"b": 1}}), ("write", {"path": True, "content": 3}),
             ("edit", {}), ("edit", {"path": "plain.txt"}), ("edit", {"path": "plain.txt", "edits": []}),
             ("edit", {"path": "plain.txt", "edits": "nonsense"}),
             ("edit", {"path": "plain.txt", "edits": [{"oldText": "one"}]}),
             ("edit", {"path": "plain.txt", "edits": [1]}),
             ("bash", {}), ("bash", {"command": 5}), ("bash", {"command": "true", "timeout": "x"}),
             ("ls", {"path": 5}), ("ls", {"limit": "many"}), ("grep", {}), ("find", {}),
             ("grep", {"pattern": "a", "context": "x"}), ("grep", {"pattern": "a", "ignoreCase": "maybe"})]
    compare(case, read_files, calls)


def test_edit_argument_shapes(case):
    calls = [("edit", {"path": "plain.txt", "oldText": "one", "newText": "1"}),
             ("edit", {"path": "plain.txt", "edits": json.dumps([{"oldText": "two", "newText": "2"}])}),
             ("edit", {"path": "plain.txt", "edits": {"oldText": "three", "newText": "3"}}),
             ("edit", {"path": "plain.txt", "edits": [{"oldText": "1", "newText": "one"}],
                       "oldText": "2", "newText": "two"}),
             ("edit", {"path": "plain.txt", "edits": [{"oldText": "3", "newText": 3}]}),
             ("read", {"path": "plain.txt"})]
    compare(case, read_files, calls)


def test_too_large(case):
    with open(case.path("big"), "wb") as file:
        file.truncate(100 * 1024 * 1024 + 1)
    finals, _ = asm(case, [("read", {"path": "big"}),
                           ("edit", {"path": "big", "edits": [{"oldText": "a", "newText": "b"}]})])
    assert "larger than 100 MiB" in text(finals[0]) and finals[0]["isError"]
    assert "larger than 100 MiB" in text(finals[1]) and finals[1]["isError"]


# -- write --------------------------------------------------------------------

def write_files(case):
    case.write("old.txt", "old content that is longer than the new one\n")
    case.write("dir/keep", "k")
    os.symlink("old.txt", case.path("link"))


def test_write(case):
    calls = [("write", {"path": "new.txt", "content": "hello\n"}),
             ("write", {"path": "a/b/c/deep.txt", "content": "deep"}),
             ("write", {"path": "old.txt", "content": "short\n"}),
             ("write", {"path": "link", "content": "through the link\n"}),
             ("write", {"path": "empty", "content": ""}),
             ("write", {"path": "old.txt", "content": ""}),
             ("write", {"path": "unicode \u00e9\u2019\U0001f600", "content": "\u0000\u00e9\U0001f600\r\n"}),
             ("write", {"path": "surrogate", "content": "a\ud800b\udc00c\ud83d\ude00d\ufdd0e"}),
             ("write", {"path": "big", "content": "0123456789abcdef\n" * 200000}),
             ("write", {"path": "dir", "content": "x"}),
             ("write", {"path": "old.txt/under", "content": "x"}),
             ("write", {"path": "dir/keep/x/y", "content": "x"}),
             ("write", {"path": "trailing/", "content": "x"}),
             ("write", {"path": "/dev/null", "content": "gone"}),
             ("write", {"path": "x" * 300, "content": "x"}),
             ("write", {"path": "n\u0000ul", "content": "x"}),
             ("write", {"path": "@new.txt", "content": "stripped?"}),
             ("write", {"path": "~/in-home", "content": "x"})]
    compare(case, write_files, calls)


def test_write_pipes_and_locks(case):
    os.mkfifo(case.path("pipe"))
    finals, _ = asm(case, [("write", {"path": "pipe", "content": "x"})])
    assert "named pipe and nothing is reading it" in text(finals[0]), finals
    reader = case.start("cat", case.path("pipe"))
    time.sleep(0.2)
    finals, _ = asm(case, [("write", {"path": "pipe", "content": "through\n"})])
    assert not finals[0]["isError"], finals
    same(reader.communicate(timeout=10)[0], b"through\n")

    # a held lock: the call waits, and goes on when the lock is released
    path = case.write("locked", "before")
    holder = case.start("flock", path, "sh", "-c", "echo held; sleep 1")
    assert holder.stdout.readline() == b"held\n"
    started = time.monotonic()
    finals, _ = asm(case, [("write", {"path": "locked", "content": "after"})])
    assert not finals[0]["isError"] and time.monotonic() - started > 0.6, finals
    with open(path, "rb") as file:
        same(file.read(), b"after")

    # and it can be cancelled while it waits
    holder = case.start("flock", path, "sh", "-c", "echo held; sleep 30")
    assert holder.stdout.readline() == b"held\n"
    started = time.monotonic()
    finals, _ = asm(case, [{"name": "write", "args": {"path": "locked", "content": "no"}, "cancelAfterMs": 200},
                           {"name": "edit", "args": {"path": "locked", "edits": [{"oldText": "after", "newText": "no"}]},
                            "cancelAfterMs": 200}])
    assert time.monotonic() - started < 10
    for final in finals:
        same((final["isError"], text(final)), (True, "Operation aborted"))
    with open(path, "rb") as file:
        same(file.read(), b"after")


def test_queue(case):
    """Calls on one file that run at the same time take turns, in order."""
    path = case.write("q", "0\n")
    holder = case.start("flock", path, "sh", "-c", "echo held; sleep 0.5")
    assert holder.stdout.readline() == b"held\n"
    calls = [("edit", {"path": "q", "edits": [{"oldText": f"{i}\n", "newText": f"{i + 1}\n"}]}) for i in range(8)]
    calls.append(("write", {"path": "other", "content": "not held up"}))
    finals, lines = asm(case, calls, sequential=False)
    assert [f["isError"] for f in finals] == [False] * 9, finals
    same([line["done"] for line in lines], [8, 0, 1, 2, 3, 4, 5, 6, 7])
    with open(path, "rb") as file:
        same(file.read(), b"8\n")


def test_full_disk(case):
    """A write that cannot fit leaves the old content."""
    path = case.write("kept", "precious")
    done = case.run("sh", "-c", f"trap '' XFSZ; exec prlimit --fsize=4096 {TOOLS}", input=json.dumps({"cwd": case.work, "calls": [
        {"name": "write", "args": {"path": "kept", "content": "x" * 100000}}]}))
    assert done.code == 0, done
    final = json.loads(done.out)
    assert final["isError"] and "File too large" in text(final), final
    with open(path, "rb") as file:
        same(file.read(), b"precious")


def test_credentials(case):
    """typo's own credential files are refused by every tool that reads or changes them."""
    names = (".typo/agent/auth.json", ".pi/agent/secrets.json", ".typo/timp/wallet.key",
             ".typo/agent/agent-drive-1.json")
    for name in names + (".ssh/id_rsa",):
        path = f"{case.home}/{name}"
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as file:
            file.write("secret-material\n")
    os.symlink(f"{case.home}/{names[0]}", case.path("innocent"))
    os.link(f"{case.home}/{names[1]}", case.path("hard"))
    calls = []
    for path in [f"~/{name}" for name in names] + ["innocent", "hard"]:
        calls += [("read", {"path": path}), ("write", {"path": path, "content": "x"}),
                  ("edit", {"path": path, "edits": [{"oldText": "secret", "newText": "x"}]})]
    calls.append(("grep", {"pattern": "secret", "path": case.home}))
    finals, _ = asm(case, calls)
    for (name, args), final in zip(calls, finals):
        assert "secret-material" not in text(final), (args, final)
    for final in finals[:-1]:
        assert final["isError"] and "credential file" in text(final), final
    same(text(finals[-1]), "No matches found")
    for name in names:
        with open(f"{case.home}/{name}") as file:
            same(file.read(), "secret-material\n", name)


def test_preview(case):
    case.write("p", "a\nb\nc\n")
    finals, lines = asm(case, [
        {"name": "edit", "args": {"path": "p", "edits": [{"oldText": "b", "newText": "B"}]}, "preview": True},
        {"name": "write", "args": {"path": "p", "content": "a\nc\n"}, "preview": True},
        # the file changes after the user was shown what a write replaces
        {"name": "write", "args": {"path": "p", "content": "mine\n"}, "preview": True,
         "then": {"path": case.path("p"), "content": "theirs\n"}},
        {"name": "write", "args": {"path": "p", "content": "mine\n"}, "preview": True},
    ])
    previews = [line["result"] for line in lines if "preview" in line]
    same(previews[0]["diff"], " 1 a\n-2 b\n+2 B\n 3 c")
    assert previews[1]["diff"] == "  a\n- B\n  c", previews[1]
    assert finals[2]["isError"] and "changed after the user was asked" in text(finals[2]), finals[2]
    assert not finals[3]["isError"]
    with open(case.path("p"), "rb") as file:
        same(file.read(), b"mine\n")


# -- edit ---------------------------------------------------------------------

def edit_files(case):
    case.write("code.py", "def f(x):\n    return x + 1\n\n\ndef g(y):\n    return y + 1\n")
    case.write("crlf.txt", "a\r\nb\r\nc\r\n")
    case.write("mixed.txt", "a\r\nb\nc\rd\r\ne\n\rf")
    case.write("cr.txt", "a\rb\rc\r")
    case.write("bom.txt", b"\xef\xbb\xbfalpha\nbeta\n")
    case.write("space.txt", "trail   \nnext\t\nlast  ")
    case.write("quote.txt", "say \u201chello\u201d \u2014 it\u2019s \u2212 fine\n")
    case.write("wide.txt", "\uff26\uff55\uff4c\uff4c width \ufb01le \u00bd x\u00b2 \u212b\n")
    case.write("marks.txt", "e\u0301a \u00e9b \u0915\u093f \u1100\u1161\u11a8 \uac01\n")
    case.write("indent.txt", "if a:\n    b\n\n    c\nd\n")
    case.write("repeat.txt", "aaaa\nabab\n")
    case.write("bad.txt", b"ok\xff\n")
    case.write("noeol.txt", "x\ny")
    os.mkfifo(case.path("pipe"))


def test_edit(case):
    def edit(name, *pairs):
        return ("edit", {"path": name, "edits": [{"oldText": a, "newText": b} for a, b in pairs]})

    calls = [
        edit("code.py", ("    return x + 1", "    return x + 2")),
        edit("code.py", ("return", "give")),
        edit("code.py", ("absent", "x")),
        edit("code.py", ("", "x")),
        edit("code.py", ("def f", "def F"), ("", "x")),
        edit("code.py", ("def f", "def F"), ("absent", "x")),
        edit("code.py", ("def f", "def F"), ("return", "x")),
        edit("code.py", ("def f(x):\n", "def f(x, z):\n"), ("def g(y):", "def g(y, z):")),
        edit("code.py", ("def g(y, z):\n    return", "A"), ("    return y", "B")),
        edit("code.py", ("def g", "def g")),
        edit("code.py", ("def g", "def g"), ("x + 2", "x + 2")),
        edit("code.py", ("   ", "  ")),
        edit("code.py", (" \n", "\n")),
        edit("crlf.txt", ("a\nb", "A\nB\nnew")),
        edit("crlf.txt", ("c\r\n", "C\r\n")),
        edit("mixed.txt", ("b\nc", "B\nC\nD")),
        edit("mixed.txt", ("e\n\n", "E\n\n\n")),
        edit("cr.txt", ("b\n", "B\n\n")),
        edit("bom.txt", ("alpha", "ALPHA")),
        edit("space.txt", ("trail\nnext\n", "T\nN\n")),
        edit("space.txt", ("N\nlast", "L")),
        edit("quote.txt", ('say "hello" - it\'s - fine', "done")),
        edit("wide.txt", ("Full width file 1\u20442 x2 \u00c5", "plain")),
        edit("marks.txt", ("e", "E")),
        edit("marks.txt", ("\u00e9a", "E")),
        edit("marks.txt", ("\u0915", "K")),
        edit("marks.txt", ("\uac01 \uac01", "H")),
        edit("indent.txt", ("if a:\n  ", "if b:\n  ")),
        edit("indent.txt", ("b\n    ", "B\n    ")),
        edit("repeat.txt", ("aa", "b")),
        edit("repeat.txt", ("aaa", "b")),
        edit("repeat.txt", ("aba", "b")),
        edit("bad.txt", ("ok", "no")),
        edit("noeol.txt", ("y", "z\n")),
        edit("missing", ("a", "b")),
        edit(".", ("a", "b")),
        edit("pipe", ("a", "b")),
        edit("/dev/null", ("a", "b")),
    ]
    compare(case, edit_files, calls)


ALPHABET = ["a", "b", "c", " ", " ", "\t", "\n", "\n", "\n", "\r\n", "\r", "'", '"', "-", "\u2019",
            "\u201c", "\u2014", "\u00a0", "\u3000", "e", "\u0301", "\u00e9", "\ufb01", "f", "i",
            "\uff21", "A", "\u212b", "\u00c5", "\u1100", "\u1161", "\u11a8", "\uac00", "\u00bd",
            "\ufeff", "\u0085", "\U0001f600", "\u0915", "\u093f", "1", "2"]


def mangle(rng, piece):
    """What a model might send for a piece of a file: often almost it."""
    for old, new in [("\u2019", "'"), ("\u201c", '"'), ("\u2014", "-"), ("\u00a0", " "),
                     ("\ufb01", "fi"), ("\uff21", "A"), ("\u00e9", "e\u0301"), ("e\u0301", "\u00e9"),
                     (" \n", "\n"), ("\t\n", "\n"), ("\r\n", "\n")]:
        if rng.random() < 0.4:
            piece = piece.replace(old, new)
    if rng.random() < 0.15:
        piece = piece.rstrip()
    if rng.random() < 0.1:
        piece += rng.choice([" ", "\n", "\n    ", "a"])
    return piece


def test_edit_random(case):
    """Random files and near-matching edits: the same outcome, diff and bytes."""
    rng = random.Random(1)
    files, calls = {}, []
    for number in range(700):
        content = "".join(rng.choice(ALPHABET) for _ in range(rng.randrange(1, 80)))
        files[f"f{number}"] = content
        edits = []
        for _ in range(rng.choice([1, 1, 1, 2, 3])):
            start = rng.randrange(len(content))
            piece = content[start:start + rng.randrange(1, 14)]
            new = "".join(rng.choice(ALPHABET) for _ in range(rng.randrange(0, 8)))
            edits.append({"oldText": mangle(rng, piece), "newText": new})
        calls.append(("edit", {"path": f"f{number}", "edits": edits}))

    def make(case):
        for name, content in files.items():
            case.write(name, content)

    compare(case, make, calls)


def test_edit_large_diffs(case):
    """Long files, many changes, and more changed lines than the diff searches."""
    rng = random.Random(2)
    base = [f"line {i} {rng.choice('abc')}" for i in range(3000)]
    spread = [{"oldText": f"line {i} {base[i][-1]}\n", "newText": f"LINE {i}\nplus\n"} for i in range(5, 2900, 97)]

    def make(case):
        case.write("a", "\n".join(base) + "\n")
        case.write("b", "\n".join(base) + "\n")

    compare(case, make, [("edit", {"path": "a", "edits": spread}),
                         ("edit", {"path": "b", "edits": [{"oldText": "\n".join(base[100:2900]),
                                                           "newText": "\n".join(f"new {i}" for i in range(2500))}]})])


# -- ls -----------------------------------------------------------------------

NAMES = ["b", "A", "a", "B", "aa", "a1", "a10", "a2", "Z", "_x", "-x", ".hidden", "..two", "10", "9",
         "\u00e9t\u00e9", "ete", "etf", "Et\u00e9", "\u00e6", "af", "az", "\u00f8", "o", "p", "\u00df",
         "ss", "st", "\u4e2d", "\u3042", "\u0436", "\u03b1", "a b", "a-b", "a_b", "a.b", "ab",
         "a+b", "a~b", "a(1)", "a[1]", "{x}", "@x", "#x", "$x", "%x", "&x", "'x", '"x', "!x",
         "\u2019q", "\u20acuro", "\U0001f600", "file.txt", "file.TXT", "File.txt", "new\nline",
         "\u00a9", "\u00bd", "x\u00b2", "x2", "\u21165", "\u2122", "\u0142od\u017a", "lodz", "\u00d8", "o1", "stra\u00dfe",
         "strasse", "\u00c6ON", "aeon", "c\u00f4te", "cot\u00e9", "cote"]


def ls_files(case):
    for name in NAMES:
        case.write(f"names/{name}", "")
    os.mkdir(case.path("names/dir"))
    os.mkdir(case.path("names/Dir2"))
    os.symlink("dir", case.path("names/to-dir"))
    os.symlink("gone", case.path("names/broken"))
    os.mkdir(case.path("none"))
    for i in range(700):
        case.write(f"many/entry-{i:04}", "")
    for i in range(300):
        case.write(f"long/{i:03}" + "n" * 240, "")


def test_ls(case):
    calls = [("ls", {"path": "names"}), ("ls", {}), ("ls", {"path": ""}), ("ls", {"path": "none"}),
             ("ls", {"path": "many"}), ("ls", {"path": "many", "limit": 3}), ("ls", {"path": "many", "limit": 0}),
             ("ls", {"path": "many", "limit": 700}), ("ls", {"path": "many", "limit": 2.5}),
             ("ls", {"path": "many", "limit": -1}), ("ls", {"path": "long"}),
             ("ls", {"path": "names/a"}), ("ls", {"path": "missing"}), ("ls", {"path": case.work + "/names"})]
    compare(case, ls_files, calls)


# -- grep and find ------------------------------------------------------------

def search_files(case):
    case.write("a.txt", "alpha\nbeta\nALPHA\ngamma.alpha\n\n-dash\n")
    case.write("sub/b.py", "import os\n\ndef alpha():\n    return 1\n\nalpha()\n")
    case.write("sub/deep/c.md", "# alpha\r\ntext\r\n")
    case.write("long.txt", "needle " + "x" * 600 + "\n" + "needle \U0001f600" + "y" * 492 + "\U0001f600z\n")
    case.write("latin.txt", b"caf\xe9 alpha\n")
    case.write("utf16.txt", "\ufeffalpha in sixteen bits\nsecond \U0001f600\n".encode("utf-16-le"))
    case.write("bom.txt", b"\xef\xbb\xbfalpha after a mark\n")
    case.write(".hidden/h.txt", "alpha hidden\n")
    case.write(".gitignore", "ignored.txt\n")
    case.write("ignored.txt", "alpha ignored\n")
    case.write("noeol", "alpha")
    case.write("big/many.txt", "match\n" * 500)
    case.write("big/wide.txt", ("wide " + "w" * 400 + "\n") * 300)
    case.write("bin", b"alpha\x00alpha\n")


def sorted_blocks(value):
    """ripgrep and fd search folders in parallel: the order of files is not fixed."""
    head, mark, notices = value.partition("\n\n[")
    return "\n".join(sorted(head.split("\n"))) + mark + notices


def need(*programs):
    for program in programs:
        if not shutil.which(program):
            raise Skip(f"{program} is not installed")


def test_grep(case):
    need("rg")
    calls = [("grep", {"pattern": "alpha"}), ("grep", {"pattern": "alpha", "ignoreCase": True}),
             ("grep", {"pattern": "a.pha", "literal": True}), ("grep", {"pattern": "a.pha"}),
             ("grep", {"pattern": "-dash"}), ("grep", {"pattern": "alpha", "path": "sub", "context": 2}),
             ("grep", {"pattern": "alpha", "path": "a.txt", "context": 1}),
             ("grep", {"pattern": "alpha", "path": "sub/b.py", "context": 100}),
             ("grep", {"pattern": "alpha", "path": "sub", "context": 1.5}),
             ("grep", {"pattern": "alpha", "glob": "*.py"}), ("grep", {"pattern": "alpha", "glob": "!*.txt"}),
             ("grep", {"pattern": "needle", "path": "long.txt"}),
             ("grep", {"pattern": "needle", "path": "long.txt", "context": 1}),
             ("grep", {"pattern": "nothing at all"}), ("grep", {"pattern": "("}),
             ("grep", {"pattern": "alpha", "path": "missing"}), ("grep", {"pattern": "alpha", "path": "/dev/null"}),
             ("grep", {"pattern": "match", "path": "big/many.txt"}),
             ("grep", {"pattern": "match", "path": "big/many.txt", "limit": 3}),
             ("grep", {"pattern": "match", "path": "big/many.txt", "limit": 0}),
             ("grep", {"pattern": "match", "path": "big/many.txt", "limit": 500, "context": 2}),
             ("grep", {"pattern": "wide", "path": "big/wide.txt"}),
             ("grep", {"pattern": "caf", "context": 1}), ("grep", {"pattern": "sixteen", "context": 1}),
             ("grep", {"pattern": "alpha", "path": "bin"}), ("grep", {"pattern": ""  , "path": "noeol"})]
    compare(case, search_files, calls, normalize=sorted_blocks)


def test_nul_in_a_search(case):
    """A pattern with a NUL byte is refused: the program would search for the part before it."""
    need("rg")
    calls = [("grep", {"pattern": "\0zz"}), ("grep", {"pattern": "alpha\0zz", "path": "sub"}),
             ("grep", {"pattern": "alpha", "glob": "*.py\0zz"}), ("grep", {"pattern": "alpha"})]
    if shutil.which("fd") or shutil.which("fdfind"):
        calls += [("find", {"pattern": "a*\0zz"}), ("find", {"pattern": "sub/*\0zz"}),
                  ("find", {"pattern": "*", "path": "sub\0zz"})]
    finals = compare(case, search_files, calls, normalize=sorted_blocks)
    assert [final["isError"] for final in finals] == [True] * 3 + [False] + [True] * (len(calls) - 4), finals


def test_file_urls(case):
    """A path that is a file URL: what it names, and an error for one that names nothing."""
    need("rg")
    if not (shutil.which("fd") or shutil.which("fdfind")):
        raise Skip("fd is not installed")
    calls = []
    for url in ("file://notes.txt", "file://sub", "file:///%zz", "file:///%2f", "file:///a%", "file://localhostx/a"):
        calls += [("read", {"path": url}), ("write", {"path": url, "content": "x"}), ("ls", {"path": url}),
                  ("edit", {"path": url, "edits": [{"oldText": "a", "newText": "b"}]}),
                  ("grep", {"path": url, "pattern": "a"}), ("find", {"path": url, "pattern": "*"})]
    refused = len(calls)
    calls += [("read", {"path": url}) for url in ("file://", "file://localhost", "file://?q", "file://#f")]
    calls += [("ls", {"path": f"file://localhost{case.work}/sub"}), ("ls", {"path": f"file://{case.work}/sub?x"})]
    finals = compare(case, search_files, calls, normalize=sorted_blocks)
    assert all(final["isError"] for final in finals[:refused]), finals
    # the permission checks look at the path first
    asked = "".join(json.dumps({"jsonrpc": "2.0", "id": i, "method": "tools/call",
                                "params": {"name": name, "arguments": arguments}}) + "\n"
                    for i, (name, arguments) in enumerate(calls[:refused]))
    for mode in ("unrestricted", "ask", "auto"):
        done = case.typo("mcp", "serve", "--permission-mode", mode, input=asked)
        same((mode, done.code, len(done.out.splitlines())), (mode, 0, refused), repr(done))


def test_find(case):
    if not (shutil.which("fd") or shutil.which("fdfind")):
        raise Skip("fd is not installed")
    calls = [("find", {"pattern": "*.txt"}), ("find", {"pattern": "*"}), ("find", {"pattern": "*.py", "path": "sub"}),
             ("find", {"pattern": "sub/*.py"}), ("find", {"pattern": "**/*.md"}), ("find", {"pattern": "deep/*"}),
             ("find", {"pattern": "deep"}), ("find", {"pattern": "nothing"}), ("find", {"pattern": "["}),
             ("find", {"pattern": "*", "path": "missing"}), ("find", {"pattern": "*.txt", "path": "a.txt"})]
    compare(case, search_files, calls, normalize=sorted_blocks)
    finals, _ = asm(case, [("find", {"pattern": "*", "limit": 2}), ("find", {"pattern": "*", "path": "big", "limit": 2})])
    for final in finals:
        assert text(final).endswith("[2 results limit reached. Use limit=4 for more, or refine pattern]"), final
        same(final["result"]["details"], {"resultLimitReached": 2.0})


def test_search_cancel(case):
    need("rg")
    case.write("x", "x\n")
    started = time.monotonic()
    os.makedirs(f"{case.home}/.typo/agent/bin")
    with open(f"{case.home}/.typo/agent/bin/rg", "w") as file:   # a real program that takes long
        file.write("#!/bin/sh\nexec sleep 30\n")
    os.chmod(f"{case.home}/.typo/agent/bin/rg", 0o755)
    finals, _ = asm(case, [{"name": "grep", "args": {"pattern": "x"}, "cancelAfterMs": 200}])
    same((finals[0]["isError"], text(finals[0])), (True, "Operation aborted"))
    assert time.monotonic() - started < 10


def test_names_that_are_not_utf8(case):
    need("rg")

    def make(case):
        for name in (b"bad\xff.txt", b"caf\xc3.txt", b"ok.txt"):
            with open(os.fsencode(case.work) + b"/" + name, "wb") as file:
                file.write(b"alpha \xfe line\n")

    calls = [("ls", {}), ("grep", {"pattern": "alpha"}), ("grep", {"pattern": "alpha", "context": 1}),
             ("find", {"pattern": "*.txt"}), ("bash", {"command": "ls"})]
    if not (shutil.which("fd") or shutil.which("fdfind")):
        calls.pop(3)
    compare(case, make, calls, normalize=sorted_blocks)


# -- bash ---------------------------------------------------------------------

def log_names(value):
    return re.sub(r"typo-bash-[0-9a-f]+\.log", "typo-bash-X.log", value)


def test_bash(case):
    commands = [
        "true", "false", "echo hello", "printf 'no newline'", "printf '\\n\\n'", "echo out; echo err >&2; echo out2",
        "exit 42", "kill -TERM $$", "kill -KILL $$", "nosuchcommand-xyz", "cat", "pwd", "echo $GIT_EDITOR $AI_AGENT",
        "printf '\\357\\273\\277bom\\n'", "printf 'a\\377b\\342\\202c\\360'", "printf '\\342'; sleep 0.2; printf '\\202\\254\\n'",
        "seq 1999", "seq 2000", "seq 2001", "seq 100000", "seq 3000 | head -c 100",
        "head -c 51200 /dev/zero | tr '\\0' a", "head -c 51201 /dev/zero | tr '\\0' a",
        "head -c 200000 /dev/zero | tr '\\0' b; echo; echo tail", "seq 10; head -c 100000 /dev/zero | tr '\\0' c",
        "for i in $(seq 100); do head -c 999 /dev/zero | tr '\\0' d; echo; done",
        "python3 -c \"print('\u00e9' * 40000)\"", "python3 -c \"print('x' + '\u20ac' * 30000, end='')\"",
        "(sleep 3; echo late) & echo now", "echo $'a\\x1b[31mred'", "test -t 0 || echo no-terminal",
        "rm -f /nonexistent; echo \"$0\" | sed s,.*/,,",
    ]
    compare(case, nothing, [("bash", {"command": c}) for c in commands], normalize=log_names)


def test_nul_in_a_command(case):
    """Nothing of a command with a NUL byte runs."""
    calls = [("bash", {"command": c}) for c in ("echo ran > ran.txt\0; echo rest", "touch ran\0", "\0", "echo fine")]
    finals = compare(case, nothing, calls)
    assert [final["isError"] for final in finals] == [True, True, True, False], finals
    assert not os.listdir(case.work), os.listdir(case.work)


def test_bash_errors(case):
    calls = [("bash", {"command": "echo started; sleep 20", "timeout": 0.5}),
             ("bash", {"command": "sleep 20", "timeout": 0.2}),
             ("bash", {"command": "seq 5000; sleep 20", "timeout": 1}),
             ("bash", {"command": "true", "timeout": 0}), ("bash", {"command": "true", "timeout": -1}),
             ("bash", {"command": "true", "timeout": 3e6}), ("bash", {"command": "true", "timeout": 1e300}),
             ("bash", {"command": "true", "timeout": 0.0001}), ("bash", {"command": "echo fine", "timeout": 5})]
    compare(case, nothing, calls[:7] + calls[8:], normalize=log_names)


def test_bash_output(case):
    finals, _ = asm(case, [("bash", {"command": "seq 100000"})], env={"TMPDIR": case.work})
    details = finals[0]["result"]["details"]
    path = details["fullOutputPath"]
    assert path.startswith(case.work + "/typo-bash-"), details
    with open(path, "rb") as file:
        same(file.read(), b"".join(b"%d\n" % i for i in range(1, 100001)))
    same(stat.S_IMODE(os.stat(path).st_mode), 0o600)
    structured = finals[0]["result"]["structuredContent"]
    same(structured["truncated"], False)
    same(details["truncation"]["totalLines"], 100000)
    same(details["truncation"]["outputLines"], 2000)

    finals, _ = asm(case, [("bash", {"command": "yes abcdefg | head -c 3000000"})], env={"TMPDIR": case.work})
    structured = finals[0]["result"]["structuredContent"]
    same(structured["truncated"], True)
    assert "bytes omitted" in structured["output"] and len(structured["output"]) < 1_100_000
    same(structured["full_output_path"], finals[0]["result"]["details"]["fullOutputPath"])
    # no place for the log: the command still runs
    finals, _ = asm(case, [("bash", {"command": "seq 5000"})], env={"TMPDIR": case.work + "/no"})
    assert not finals[0]["isError"] and "Full output" not in text(finals[0]), finals
    # a command that removes its own log
    finals, _ = asm(case, [("bash", {"command": "seq 5000; sleep 0.5; rm $TMPDIR/typo-bash-*"})], env={"TMPDIR": case.work})
    assert "Full output" not in text(finals[0]), finals


def alive(pid):
    try:
        with open(f"/proc/{pid}/stat") as file:
            return file.read().rsplit(")", 1)[1].split()[0] != "Z"
    except FileNotFoundError:
        return False


def test_bash_processes(case):
    """A timeout or cancel ends everything the command started; success leaves background jobs."""
    finals, _ = asm(case, [("bash", {"command": "sleep 30 & echo $! > one; wait", "timeout": 0.5}),
                           {"name": "bash", "args": {"command": "echo begun; sleep 30 & echo $! > two; wait"},
                            "cancelAfterMs": 500},
                           ("bash", {"command": "sleep 5 >/dev/null 2>&1 & echo $! > three"})])
    same(text(finals[0]), "Command timed out after 0.5 seconds")
    same((finals[1]["isError"], text(finals[1])), (True, "begun\n\n\nCommand aborted"))
    pids = []
    for name in ("one", "two", "three"):
        with open(case.path(name)) as file:
            pids.append(int(file.read()))
    time.sleep(0.2)
    same([alive(pid) for pid in pids], [False, False, True])
    os.kill(pids[2], 9)     # the sleep this test started


def test_bash_terminal(case):
    """A command that reads the terminal is stopped by the system; it is not left waiting."""
    pane = case.terminal(f"echo '{{\"cwd\":\"{case.work}\",\"calls\":[{{\"name\":\"bash\",\"args\":"
                         f"{{\"command\":\"read x </dev/tty\"}}}}]}}' | {TOOLS} >result 2>&1; echo FINI''SHED")
    case.wait_screen(pane, "FINISHED", 20)
    with open(case.path("result")) as file:
        final = json.loads(file.read())
    assert final["isError"] and "asked for input in the terminal" in text(final), final


def test_bash_settings(case):
    finals, _ = asm(case, [("bash", {"command": "echo $X $0"})],
                    settings={"shellCommandPrefix": "X=prefixed", "shellPath": "/bin/sh"})
    same(text(finals[0]), "prefixed /bin/sh\n")
    finals, _ = asm(case, [("bash", {"command": "true"})], settings={"shellPath": "/no/shell"})
    same(text(finals[0]), "Custom shell path not found: /no/shell")
    finals, _ = asm(case, [("bash", {"command": "sleep 20"})], settings={"shellToolTimeoutSeconds": 0.3})
    same(text(finals[0]), "Command timed out after 0.3 seconds")
    finals, _ = asm(case, [("bash", {"command": "true"})], cwd=case.work + "/gone")
    same(text(finals[0]), f"Working directory does not exist: {case.work}/gone\nCannot execute bash commands.")


def test_bash_environment(case):
    secrets = {"TIMP_API_KEY": "x", "TYPO_BUS_TOKEN": "y", "KEPT": "z"}
    finals, _ = asm(case, [("bash", {"command": "echo ${TIMP_API_KEY-none} ${TYPO_BUS_TOKEN-none} $KEPT; echo $PATH"})],
                    env=secrets)
    first, path = text(finals[0]).split("\n")[:2]
    same(first, "none none z")
    assert path.startswith(f"{case.home}/.typo/agent/bin:") and path.endswith(":" + f"{ASM}/build"), path


def test_bash_updates(case):
    command = "for i in $(seq 30); do echo tick $i; sleep 0.02; done"
    finals, lines = asm(case, [("bash", {"command": command})], updates=True)
    updates = [line["result"] for line in lines if "update" in line]
    assert 2 <= len(updates) <= 12, len(updates)
    same(updates[-1]["content"][0]["text"], text(finals[0]))
    assert all(len(a["content"][0]["text"]) <= len(b["content"][0]["text"]) for a, b in zip(updates, updates[1:]))


# -- definitions --------------------------------------------------------------

def test_definitions(case):
    names = ["read", "bash", "edit", "write", "grep", "find", "ls"]
    done = case.run(TOOLS, "definitions", input=json.dumps(names + ["unknown"]))
    mine = {tool["name"]: tool for tool in json.loads(done.out)}
    same(sorted(mine), sorted(names))
    listed = Rust(case).ask("tools/list", {})["result"]["tools"]
    theirs = {tool["name"]: tool for tool in listed}
    for name in names:
        same(mine[name]["description"], theirs[name]["description"], name)
        parameters = mine[name]["parameters"]
        if name == "bash":      # the MCP server has no background shells and leaves these out
            del parameters["properties"]["background"], parameters["properties"]["label"]
        assert parameters == theirs[name]["inputSchema"], (name, parameters, theirs[name]["inputSchema"])
