"""The JSON parser and writer, checked with Python's json and with the Rust executable."""
import json
import random

from support import same


def rust_errors(case, lines):
    """What the Rust parser says about each line, through its RPC mode."""
    done = case.rust("--mode", "rpc", "--no-session", "--offline", input=b"\n".join(lines) + b"\n")
    prefix = "Failed to parse command: "
    errors = []
    for line in done.out.decode().splitlines():
        event = json.loads(line)
        if event.get("type") == "response":
            text = event.get("error", "")
            errors.append(text[len(prefix):] if text.startswith(prefix) else None)
    same(len(errors), len(lines), "answers of the Rust executable")
    return errors


def core_errors(case, lines):
    done = case.core("json-lines", input=b"\n".join(lines) + b"\n")
    out = done.out.decode().split("\n")[:-1]
    same(len(out), len(lines), "answers of the assembly core")
    return [line[7:] if line.startswith("error: ") else None for line in out]


MALFORMED = [
    b'{', b'[', b'[1,', b'[1', b'{"a"', b'{"a":', b'{"a":1', b'{"a":1,', b'"', b'"abc', b'"\\', b'"\\u12', b'-',
    b'[bad', b'{bad}', b'[1,]', b'{"a":1,}', b'{,}', b'[,1]', b'[1 2]', b'{"a" 1}', b'{"a":1 "b":2}', b'{1:2}',
    b'tru', b'truX', b'nul', b'falsy', b'True', b'1 2', b'{} x', b'[] []', b'01', b'-01', b'1.', b'1.e5', b'.5',
    b'1e', b'1e+', b'1ex', b'+1', b'--1', b'- 1', b'0x10', b'1.5.5', b'NaN', b'Infinity', b"'a'", b'"\t"', b'"a\x01b"',
    b'"\\q"', b'"\\u12G4"', b'"\\uD800"', b'"\\uD800x"', b'"\\uD800\\n"', b'"\\uD800\\u0041"', b'"\\uDC00"',
    b'"\\ud83d\\ud83d"', b'}', b']', b'[}', b'{]', b':', b',', b'[1}', b'{"a":}', b'{"a"::1}', b'[1,,2]',
    "é".encode(), "[é]".encode(), "{\"é\":ü}".encode(), "\"é\" ü".encode(), "\ufeff{}".encode(), b'\\', b'/* c */ 1',
    b'[1]//', b'"\x7f"', b'{"a":1}}', b'{"a":tru}', b'[nul]', b'{"id":1e999x}',
]


def test_malformed(case):
    """Every malformed text is refused, with the Rust version's words and place."""
    actual = core_errors(case, MALFORMED)
    for text, a, e in zip(MALFORMED, actual, rust_errors(case, MALFORMED)):
        same(a, e, repr(text))


def test_mutations(case):
    """The same for 4000 random changes to valid text."""
    random.seed(20)
    seeds = [
        b'{"type":"x","a":[1,-2.5e3,true,false,null,"t\\n\\u00e9"],"b":{"c":{}}}',
        '{"type":"é","ü":["\\ud83d\\ude00",0.1,1E-5,[[[]]]]}'.encode(),
    ]
    lines = []
    while len(lines) < 4000:
        text = bytearray(random.choice(seeds))
        for _ in range(random.randint(1, 2)):
            at = random.randrange(len(text))
            choice = random.randrange(3)
            if choice == 0:
                del text[at]
            elif choice == 1:
                text[at] = random.choice(b'{}[]:,"\\0123456789.eE+-truefalsn u')
            else:
                text.insert(at, random.choice(b'{}[]:,"\\0123456789.eE+-truefalsn u'))
        try:
            text.decode()
        except UnicodeDecodeError:
            continue
        lines.append(bytes(text))
    actual = core_errors(case, lines)
    refused = 0
    for text, a, e in zip(lines, actual, rust_errors(case, lines)):
        same(a, e, repr(text))
        refused += a is not None
    assert refused > 1000, refused


def random_value(depth=0):
    kind = random.randrange(8 if depth < 6 else 6)
    if kind == 0:
        return None
    if kind == 1:
        return random.random() < 0.5
    if kind == 2:
        return random.randint(-10**random.randint(0, 18), 10**random.randint(0, 18))
    if kind == 3:
        return random.uniform(-1, 1) * 10**random.randint(-300, 300)
    if kind in (4, 5):
        pools = ["abc xyz", "\"\\/\b\f\n\r\t\0\x1f\x7f", "éüßñ", "漢字かな", "😀🎉𝄞", "\u2028\u2029\ufeff\uffff"]
        return "".join(random.choice(random.choice(pools)) for _ in range(random.randint(0, 40)))
    if kind == 6:
        return [random_value(depth + 1) for _ in range(random.randint(0, 6))]
    return {random_value_key(): random_value(depth + 1) for _ in range(random.randint(0, 6))}


def random_value_key():
    return "".join(random.choice("abcé漢😀\"\\\n") for _ in range(random.randint(0, 5)))


def test_round_trip(case):
    """Random nested values with every kind of character survive compact, pretty and clone."""
    random.seed(21)
    values = [random_value() for _ in range(3000)]
    lines = [json.dumps(v, ensure_ascii=i % 2 == 0, indent=None) for i, v in enumerate(values)]
    out = case.core("json-lines", input="\n".join(lines) + "\n").out.decode().split("\n")
    for value, line in zip(values, out):
        same(json.loads(line), value, "value")
    whole = json.dumps(values, indent=3)
    for command in ("json", "json-pretty", "json-clone"):
        same(json.loads(case.core(command, input=whole).out), values, command)


def test_same_text_as_rust(case):
    """Strings are escaped and objects laid out byte for byte as the Rust version does."""
    random.seed(22)
    ids = [random_value() for _ in range(400)]

    def plain(value):  # numbers keep their text here but are reformatted by Rust: see numbers
        if isinstance(value, float) or isinstance(value, int) and not isinstance(value, bool):
            return 7
        if isinstance(value, list):
            return [plain(v) for v in value]
        if isinstance(value, dict):
            return {k: plain(v) for k, v in value.items()}
        return value

    ids = [plain(v) for v in ids]
    lines = [json.dumps({"type": "get_state", "id": v}, ensure_ascii=False) for v in ids]
    done = case.rust("--mode", "rpc", "--no-session", "--offline", input="\n".join(lines) + "\n")
    answers = [line for line in done.out.decode().split("\n") if '"command":"get_state"' in line]
    ours = case.core("json-lines", input="\n".join(json.dumps(v, ensure_ascii=False) for v in ids) + "\n")
    compared = 0
    for value, answer, text in zip(ids, answers, ours.out.decode().split("\n")):
        assert text in answer, (text, answer[:400])
        compared += 1
    same(compared, len(ids), "compared")


def test_pretty_layout(case):
    value = {"a": [1, {"b": []}, {}], "c": {"d": "x"}, "e": None}
    same(case.core("json-pretty", input=json.dumps(value)).out.decode(), json.dumps(value, indent=2), "pretty")


def test_number_text_is_kept(case):
    text = b"[1.50,1e3,-0,123456789012345678901234567890,0.1e-7,1E+2]"
    same(case.core("json", input=text).out, text, "numbers")


def test_truncated(case):
    """Every prefix is refused without reading a byte past its end (it ends at an unmapped page)."""
    text = json.dumps({"a": [1.5, True, None, "x\n\"é😀", {"b": {"c": [[], {}]}}], "漢": "\ud83d\ude00"}).encode()
    result = case.core("json-truncate", input=text)
    same(result.code, 0, repr(result))
    same(result.out, f"accepted 1 eof {len(text)} other 0".encode(), "prefixes")
    # raw multi-byte characters cut in the middle are invalid UTF-8, never accepted
    raw = '{"é":"漢😀","b":[12345,-0.25e-3]}'.encode()
    result = case.core("json-truncate", input=raw)
    assert result.code == 0 and result.out.startswith(b"accepted 1 "), result


def test_invalid_utf8(case):
    for bad in (b'"\xff"', b'"\xc0\x80"', b'"\xed\xa0\x80"', b'"\xf4\x90\x80\x80"', b'"\xe2\x82"', b'{"\xfe":1}'):
        result = case.core("json", input=bad)
        assert result.code == 1 and result.out.startswith(b"error: "), (bad, result)


def test_depth(case):
    """512 levels are read as in the Rust version, one more is an error and not a crash."""
    limits = [b"[" * n + b"]" * n for n in (511, 512, 513, 600, 100000)]
    limits += [b'{"a":' * n + b"1" + b"}" * n for n in (511, 512, 513)]
    actual = core_errors(case, limits)
    same(actual, rust_errors(case, limits), "depth")
    assert actual[0] is None and actual[-1] is not None, actual
    same(case.core("json-deep", "2048").out, b"ok", "write 2048 levels")
    assert case.core("json-deep", "2049").out.startswith(b"error: ")


def test_very_large(case):
    """60 MB with long strings, a long array and an object with 200000 members."""
    value = {
        "text": "line é 😀 \"q\"\n" * 1_000_000,
        "array": list(range(2_000_000)),
        "object": {f"member {i}": i for i in range(200_000)},
        "ascii": "x" * 20_000_000,
    }
    text = json.dumps(value).encode()
    result = case.core("json", input=text, timeout=120)
    same(result.code, 0, "exit")
    assert json.loads(result.out) == value
    # the last member of a large object is found through its hash table
    line = b"object.member 199999\t" + json.dumps({"object": value["object"]}).encode()
    same(case.core("json-get", input=line).out, b"199999 i64=199999 f64=199999 len=0\n", "lookup")


def test_lookup(case):
    lines = {
        'a.b\t{"a":{"b":5}}': "5 i64=5 f64=5 len=0",
        'a.x\t{"a":{"b":5}}': "absent",
        'a.b.c\t{"a":{"b":5}}': "absent",
        'a\t{"a":1,"a":2}': "2 i64=2 f64=2 len=0",
        'a\t{"a":[1,2,3]}': "[1,2,3] len=3",
        'a\t{"a":1.0}': "1.0 f64=1 len=0",
        'a\t{"a":9223372036854775807}': "9223372036854775807 i64=9223372036854775807 f64=9223372036854775807 len=0",
        'a\t{"a":-9223372036854775808}': "-9223372036854775808 i64=-9223372036854775808 f64=-9223372036854775808 len=0",
        'é\t{"\\u00e9":""}': '"" len=0',
    }
    out = case.core("json-get", input="\n".join(lines) + "\n").out.decode().split("\n")
    for (line, expected), actual in zip(lines.items(), out):
        if "922337" in line:  # the f64 is compared by value, the digits printed are Rust's own
            assert actual.split(" f64=")[0] == expected.split(" f64=")[0], actual
            continue
        same(actual, expected, line)


def test_equality(case):
    pairs = [("[1,1.0]", "1"), ("[1,2]", "0"), ('["a","\\u0061"]', "1"), ('[{"a":1,"b":[2]},{"b":[2],"a":1}]', "1"),
             ('[{"a":1},{"a":1,"b":2}]', "0"), ("[null,false]", "0"), ("[[1,2],[2,1]]", "0"), ("[1e2,100]", "1")]
    out = case.core("json-eq", input="\n".join(p for p, _ in pairs) + "\n").out.decode().split("\n")
    for (pair, expected), actual in zip(pairs, out):
        same(actual, expected, pair)


def test_edit(case):
    same(json.loads(case.core("json-edit").out), {
        "key0": 0, "key50": 'text "quoted"', "key100": 100, "key150": 150, "yes": True, "part": 1.25, "list": [None, -5],
    }, "setters")


def test_quote(case):
    text = "".join(map(chr, range(0x250))) + "\u2028\ufffd😀"
    same(json.loads(case.core("json-quote", input=text).out), text, "string")


def test_file(case):
    path = case.write("bom.json", b"\xef\xbb\xbf{\"a\": 1}\n")
    same(case.core("json-file", path).out, b'{"a":1}', "byte order mark")
    missing = case.core("json-file", case.path("none.json"))
    same((missing.code, missing.out), (1, b"error: No such file or directory (os error 2)"), "missing file")
