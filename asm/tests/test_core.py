"""The shared core other than JSON: text, numbers, time, files, processes, the event loop."""
import datetime
import fcntl
import os
import random
import re
import signal
import stat
import struct
import subprocess
import sys
import time
from decimal import ROUND_HALF_EVEN, Decimal

from support import ASM, CORE, same


def lines(result):
    assert result.code == 0, result
    return result.out.decode().split("\n")[:-1]


def test_shortest_floats(case):
    """Doubles print with the fewest digits that read back as the same one, and the closest of those."""
    random.seed(1)
    values = [0.1, 1 / 3, 1e21, 1e-7, 123456.789, 5e-324, 1.7976931348623157e308, 2.0**53, 100.0, 1e300, 0.3, 4.35]
    values += [2.0**n for n in range(-24, 84)] + [2.0**64 * (1 + n * 2**-52) for n in range(-50, 50)]
    while len(values) < 20000:
        value = struct.unpack("<d", random.randbytes(8))[0] if len(values) % 2 else round(random.uniform(0, 1e4), random.randint(0, 9))
        if value == value and abs(value) != float("inf"):
            values.append(value)
    # given as the shortest digits; only values that the reader promises to get exactly
    values = [v for v in values if len(repr(v).split("e")[0].replace(".", "").strip("-0")) <= 17 and 1e-8 < abs(v) < 1e25]
    out = lines(case.core("f64", input="\n".join(map(repr, values)) + "\n"))
    same(len(out), len(values), "count")
    for value, line in zip(values, out):
        display, text = line.split(" ")
        same(float(display), value, repr(value))
        same(float(text), value, repr(value))
        assert "e" not in display, line
        ours, best = Decimal(display), Decimal(repr(value))         # Python's are the shortest and closest
        assert ours == best or abs(ours - Decimal(value)) == abs(best - Decimal(value)), (display, value)
        assert len(ours.normalize().as_tuple().digits) <= len(best.normalize().as_tuple().digits), (display, value)


def test_float_text(case):
    """Fixed expectations: Rust's `{}` and the JSON library's form."""
    table = {"0": "0 0", "-0": "-0 -0", "1.0": "1 1", "0.001": "0.001 0.001", "-2.50": "-2.5 -2.5", "1e3": "1000 1000",
             "nan": "NaN null", "inf": "inf null", "-infinity": "-inf null", "": "bad", "1x": "bad", "1e": "bad",
             ".5": "0.5 0.5", "5.": "5 5", ".": "bad", "+3": "3 3", " 1": "bad"}
    same(dict(zip(table, lines(case.core("f64", input="\n".join(table) + "\n")))), table, "floats")
    # halfway between two shortest forms Rust takes the larger one, where Python takes the even one
    same(lines(case.core("f64", input="2.98023223876953125e-8\n"))[0].split()[0], "0.000000029802322387695313", "2^-25")


def test_fixed_decimals(case):
    random.seed(2)
    values = [0.5, 1.5, 2.5, 0.125, 0.375, 1.005, 2.675, 0.0, 9.995, 0.045, 1e9 + 0.5, 99.995]
    values += [random.uniform(0, 10**random.randint(0, 6)) for _ in range(5000)]
    values += [-v for v in values[1:100]]
    for places in range(5):
        out = lines(case.core("f64-fixed", str(places), input="\n".join(map(repr, values)) + "\n"))
        for value, actual in zip(values, out):
            expected = str(Decimal(value).quantize(Decimal(1).scaleb(-places), rounding=ROUND_HALF_EVEN))
            same(actual, expected, f"{value!r} with {places}")


def test_integers(case):
    table = {"0": "0 0 0", "42": "42 42 2a", "-7": "-7 bad", "+7": "7 bad", "": "bad bad", "-": "bad bad", "1 ": "bad bad",
             "9223372036854775807": "9223372036854775807 9223372036854775807 7fffffffffffffff",
             "9223372036854775808": "bad 9223372036854775808 8000000000000000",
             "-9223372036854775808": "-9223372036854775808 bad", "-9223372036854775809": "bad bad",
             "18446744073709551615": "bad 18446744073709551615 ffffffffffffffff", "18446744073709551616": "bad bad"}
    same(dict(zip(table, lines(case.core("i64", input="\n".join(table) + "\n")))), table, "integers")


def test_time(case):
    random.seed(3)
    epoch = datetime.datetime(1970, 1, 1)
    stamps = [0, 951782400000, 951868799999, 4107542400000, -1, -86400000, 1798608960123]
    stamps += [random.randint(-62135596800000, 253402300799999) for _ in range(5000)]
    out = lines(case.core("iso", input="\n".join(map(str, stamps)) + "\n"))
    for stamp, line in zip(stamps, out):
        date = epoch + datetime.timedelta(milliseconds=stamp)
        expected = f"{date.year:04}-{date.month:02}-{date.day:02}T{date.hour:02}:{date.minute:02}:{date.second:02}.{stamp % 1000:03}Z"
        same(line, f"{expected} {(date.weekday() + 1) % 7} {stamp}", str(stamp))
    # fields roll over
    same(lines(case.core("civil", input="[2026,1,1,24,0,0,0]\n[2026,3,0,0,0,0,0]\n")),
         ["1767312000000", "1772236800000"], "rollover")


def test_utf8(case):
    rows = [b"abc", "é漢😀".encode(), b"\xc0\x80", b"a\xed\xa0\x80", b"ab\xf4\x90\x80\x80", b"\xe2\x82", b"\xf0\x9f\x98", b"x" * 40 + b"\xff" + b"y" * 40]
    expected = []
    for row in rows:
        try:
            row.decode()
            expected.append(str(len(row)))
        except UnicodeDecodeError as error:
            expected.append(str(error.start))
    same(lines(case.core("utf8", input=b"\n".join(rows) + b"\n")), expected, "valid prefix")
    random.seed(4)
    for _ in range(60):
        noise = bytes(random.choice(b"a\x80\xbf\xc3\xe2\x82\xac\xed\xa0\xf0\x9f\x98\xf4\x90\xff") for _ in range(200))
        same(case.core("lossy", input=noise).out, noise.decode("utf-8", "replace").encode(), repr(noise))


def test_text(case):
    rows = [" a b ", "\t\u00a0x\u3000 ", "\ufeffy", "", "   ", "\u2028z\u2029"]
    out = lines(case.core("trim", input="\n".join(rows) + "\n"))
    js_space = "\t\v\f\r \u00a0\u1680\u2028\u2029\u202f\u205f\u3000\ufeff" + "".join(map(chr, range(0x2000, 0x200b)))
    for row, line in zip(rows, out):
        ascii_only = row.strip(" \t\n\v\f\r")
        same(line, f"[{ascii_only}][{row.strip(js_space)}]", repr(row))
    random.seed(5)
    for _ in range(100):
        text = "".join(random.choice("ab") for _ in range(random.randint(0, 100)))
        what = "".join(random.choice("ab") for _ in range(random.randint(1, 8)))
        same(case.core("find", what, input=text).out.decode(),
             f"{text.find(what)} {text.find(what[0])} {text.rfind(what[0])}", f"{what} in {text}")
    rows = [f"{random.choice('abcdef')}{i}" for i in range(3000)]
    same(lines(case.core("sort", input="\n".join(rows) + "\n")), sorted(rows, key=lambda r: r[0]), "stable sort")
    same(case.core("format").out.decode(), 'a|-42|42|ff|z|%|"a\\"b\\né"|001234|00ab|0', "format")
    same(case.core("strip", input="a\x1b[31mb\x07c\u009bd").out.decode().replace("\x1b", "ESC").find("ESC"), -1, "controls")


def test_paths(case):
    rows = ["a", "../x", "/a//b/./c/..", ".", "..", "/", "../../../../..", "a/", "", "é/ü"]
    out = lines(case.core("resolve", "/one/two", input="\n".join(rows) + "\n"))
    for row, line in zip(rows, out):
        same(line, os.path.normpath(os.path.join("/one/two", row)), row)
    same(lines(case.core("input-path", input="~\n~/a b\nplain/x\nfile:///a%20b/c\n~other\n")),
         [case.home, f"{case.home}/a b", "plain/x", "/a b/c", "~other"], "input")
    target = case.write("real/file")
    os.symlink("real", case.path("link"))
    same(lines(case.core("canonical", input=f"{case.path('link/file')}\n{case.path('none')}\n")),
         [target, "error: No such file or directory (os error 2)"], "canonical")


def test_memory(case):
    same(case.core("arena").out, b"ok", "arena")
    text = os.urandom(5001)
    whole = text * 1024
    same(case.core("buffer", input=text).out, whole[len(whole) // 2:], "buffer")
    failed = case.core("oom")
    same((failed.code, failed.out), (1, b""), "out of memory")
    assert b"memory" in failed.err, failed


def test_files(case):
    path = case.path("file")
    big = os.urandom(3_000_000)
    same(case.core("write-atomic", path, input=big).out, b"ok", "write")
    same(open(path, "rb").read(), big, "contents")
    same(stat.S_IMODE(os.stat(path).st_mode), 0o600, "mode")
    os.symlink("file", case.path("link"))
    case.core("write-atomic", case.path("link"), input="new")
    assert os.path.islink(case.path("link")) and open(path).read() == "new"
    os.symlink("nowhere", case.path("dangling"))
    assert case.core("write-atomic", case.path("dangling"), input="x").out.startswith(b"error: ")
    assert case.core("write-atomic", case.path("no/such"), input="x").out.startswith(b"error: ")
    case.core("append", path, input=" more")
    same(open(path).read(), "new more", "append")
    same(case.core("create", path, input="x").out, b"error: File exists (os error 17)", "create keeps a file")
    same(case.core("create", case.path("fresh"), input="x").out, b"ok", "create")
    same(sorted(os.listdir(case.work)), ["dangling", "file", "fresh", "link"], "no temporary file left")
    os.mkdir(case.path("dir"))
    same(lines(case.core("list", case.work)), ["10 dangling", "4 dir", "8 file", "8 fresh", "10 link"], "list")
    for i in range(3000):
        os.close(os.open(case.path(f"dir/entry {i}"), os.O_CREAT))
    same(len(lines(case.core("list", case.path("dir")))), 3000, "long list")
    temp = case.core("temp", input="t", env={"TMPDIR": case.work}).out.decode()
    assert temp.startswith(f"{case.work}/typo-core-") and open(temp).read() == "t", temp
    same(stat.S_IMODE(os.stat(temp).st_mode), 0o600, "mode of a temporary file")


def test_lock(case):
    path = case.path("lock")
    same(case.core("lock", path).out.decode().split("\n")[0::2], ["ok", "ok"], "lock")
    with open(path) as held:
        fcntl.flock(held, fcntl.LOCK_EX)
        assert case.core("lock", path).out.startswith(b"error: "), "a lock held by another process"


def test_uuid(case):
    rows = [line.split(" ") for line in lines(case.core("uuid"))]
    for v7, v4 in rows:
        assert re.fullmatch(r"[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}", v7), v7
        assert re.fullmatch(r"[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}", v4), v4
    same(len({v for row in rows for v in row}), 400, "distinct")
    stamps = [v[:13] for v, _ in rows]  # random within a millisecond, as in the Rust version
    same(stamps, sorted(stamps), "time-ordered")
    assert abs(int(rows[0][0].replace("-", "")[:12], 16) - time.time() * 1000) < 60000


def test_capture(case):
    def run(timeout, limit, folder, *argv, **options):
        return case.core("capture", str(timeout), str(limit), folder, *argv, **options).out.decode().split("\n")

    same(run(0, 0, "", "cat", input="in\n"), ["ok", "code 0 signal 0 over 0", r'stdout "in\n"', 'stderr ""'], "cat")
    same(run(0, 0, case.home, "sh", "-c", "pwd; echo e >&2; exit 3"),
         ["ok", "code 3 signal 0 over 0", f'stdout "{case.home}\\n"', r'stderr "e\n"'], "code and folder")
    same(run(0, 0, "", "sh", "-c", "kill -9 $$")[1], "code 137 signal 9 over 0", "signal")
    same(run(0, 10, "", "sh", "-c", "yes | head -c 5000000")[1:3], ["code 0 signal 0 over 1", r'stdout "y\ny\ny\ny\ny\n"'], "limit")
    assert run(0, 0, "", "no-such-program")[0].startswith("error: No such file")
    assert run(0, 0, "/no/such/folder", "cat")[0].startswith("error: No such file")
    started = time.monotonic()
    assert run(200, 0, "", "sh", "-c", "sleep 30 & sleep 30")[0].startswith("error: ")
    assert time.monotonic() - started < 5
    started = time.monotonic()  # a background process that keeps stdout open does not block
    same(run(0, 0, "", "sh", "-c", "sleep 3 & echo done")[2], r'stdout "done\n"', "background")
    assert time.monotonic() - started < 2.5
    big = "x" * 3_000_000  # more than any pipe holds, both ways at once
    same(run(0, 0, "", "cat", input=big)[2], f'stdout "{big}"', "large input")
    # it closes its input without reading; that must not hang or kill us
    same(run(0, 0, "", "true", input=big)[0], "ok", "input refused")
    env = run(0, 0, "", "env")[2]
    assert "AI_AGENT=pi" in env and "PI_CODING_AGENT=true" in env, env
    leaked = run(0, 0, "", sys.executable, "-c", "import os;print(sorted(os.listdir('/proc/self/fd')))")[2]
    same(leaked, r'''stdout "['0', '1', '2', '3']\n"''', "no descriptor of ours reaches a child")


def test_which(case):
    script = case.write("bin/tool", "#!/bin/sh\n")
    case.write("bin/plain")
    os.chmod(script, 0o755)
    same(lines(case.core("which", input="tool\nplain\nnone\n" + script + "\n", env={"PATH": f"/nowhere:{case.path('bin')}"})),
         [script] + ["error: No such file or directory (os error 2)"] * 2 + [script], "which")


def test_children_end_with_us(case):
    pid = int(case.core("listed").out)
    for _ in range(100):
        try:
            with open(f"/proc/{pid}/stat") as file:
                if file.read().split(") ")[1][0] == "Z":
                    return
        except (FileNotFoundError, ProcessLookupError):  # the second: gone after open()
            return
        time.sleep(0.02)
    raise AssertionError(f"child {pid} is still running")


def test_loop(case):
    same(case.core("loop").out, b"cba123 returned 7 in time", "timers and deferred calls")
    same(case.core("loop-until").out, b"5 0 7", "nested loops")
    same(case.core("loop-child").out, b"0/0 4/0 137/9 ", "children")
    same(case.core("loop-signal").out, b"signal 15", "signal")


def test_loop_input(case):
    """stdin as a pipe that is slow, a file (which epoll refuses) and /dev/null."""
    process = case.start(CORE, "loop-echo")
    for part in (b"one ", b"two ", b"three"):
        process.stdin.write(part)
        process.stdin.flush()
        time.sleep(0.05)
    same(process.communicate(timeout=10)[0], b"one two three", "pipe")
    data = os.urandom(300_000)
    with open(case.write("data", data)) as file:
        process = case.start(CORE, "loop-echo", stdin=file)
        same(process.communicate(timeout=10)[0], data, "file")
    process = case.start(CORE, "loop-echo", stdin=subprocess.DEVNULL)
    same(process.communicate(timeout=10)[0], b"", "empty")


def test_closed_output(case):
    """A reader that goes away ends the program quietly, not by a signal."""
    process = case.start(CORE, "json")
    process.stdout.close()
    process.stdin.write(b"[" + b"1," * 500_000 + b"1]")
    process.stdin.close()
    same(process.wait(timeout=10), 0, "exit code")
    assert process.returncode != -signal.SIGPIPE


def test_formatting_arguments_do_not_use_rsp(case):
    """ERRF, ERRLN and BFMT push their arguments, so one addressed from rsp reads another."""
    import glob
    import re
    wrong = [f"{os.path.basename(path)}:{number}" for path in sorted(glob.glob(f"{ASM}/src/*.asm"))
             for number, line in enumerate(open(path), 1)
             if re.match(r"\s*(ERRF|ERRLN|BFMT)\b.*\[\s*rsp", line)]
    same(wrong, [], "lines")
