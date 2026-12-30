"""RPC get_tree on session files: both programs must answer with the same bytes."""
import json
import random
import re

import turns
from support import same

HEAD = {"type": "session", "version": 3, "id": "01a2c000-0000-7000-8000-000000000001", "timestamp": "2026-01-02T03:04:05.000Z"}


def stamp(number):
    return f"2026-01-02T{number // 3600 % 24:02}:{number // 60 % 60:02}:{number % 60:02}.000Z"


def message(identity, parent, number=0, **more):
    return {"type": "message", "id": identity, "parentId": parent, "timestamp": stamp(number),
            "message": {"role": "user", "content": f"m{identity}", "timestamp": number}, **more}


def label(identity, parent, target, text, number=0):
    entry = {"type": "label", "id": identity, "parentId": parent, "targetId": target, "timestamp": stamp(number)}
    return entry if text is None else {**entry, "label": text}


def trees(case, files):
    pair = turns.sides(case, **turns.CLOSED)
    for name, entries in files.items():
        seen = []
        for side in pair:
            path = f"{side.work}/{name}.jsonl"
            with open(path, "w") as file:
                file.writelines(json.dumps(e) + "\n" for e in [{**HEAD, "cwd": side.work}, *entries])
            seen.append(side.run("--mode", "rpc", "-ns", "--session", path, input=b'{"id":1,"type":"get_tree"}\n'))
        assert all(b'"success":true' in done.out for done in seen), (name, [(d.out[:300], d.err) for d in seen])
        fixed = [without_start(done.out) for done in seen]
        same(fixed[0], fixed[1], name)
        same((seen[0].code, seen[0].err), (seen[1].code, seen[1].err), name)


def without_start(out):
    """The line without what differs: the id and time of the thinking level both record."""
    end = re.match(rb'{"type":"response","success":true,"command":"get_tree","id":1,"data":{"leafId":"([0-9a-f]+)"', out)[1]
    out = out.replace(end, b"LEAF")
    at = out.index(b'"timestamp":"', out.index(b'"thinking_level_change"')) + 13
    return out[:at] + b"*" + out[at + 24:]


def test_labels(case):
    trees(case, {"labels": [
        message("u1", None), message("u2", "u1", 1), message("u3", "u1", 2),
        label("l1", "u3", "u1", "start", 3), label("l2", "l1", "u2", "gone", 4), label("l3", "l2", "u2", "", 5),
        label("l4", "l3", "u3", "old", 6), label("l5", "l4", "u3", "new", 7), label("l6", "l5", "none", "x", 8),
        label("l7", "l6", "l1", "a label of a label", 9), label("l8", "l7", "u1", None, 9), label("l9", "l8", "u1", "again", 10),
    ]})


def test_shapes(case):
    trees(case, {
        "parent_later": [message("b", "a", 1), message("a", None, 0), message("c", "b", 2)],
        "times": [message("a", None, 5), message("b", "a", 9), message("c", "a", 3), message("d", "a", 3),
                  {**message("e", "a"), "timestamp": "x"}, {**message("f", "a"), "timestamp": "2026-01-01T00:00:00+01:00"}],
        "missing_parent": [message("a", None), message("b", "zz", 1), message("c", "b", 2)],
        "own_parent": [message("a", None), message("x", "x"), message("b", "a", 1)],
        "repeated": [message("a", None), message("b", "a", 1), message("a", "b", 2), message("b", "a", 3), message("z", None, 4)],
    })


def test_random_trees(case):
    rng = random.Random(5)
    files = {}
    for number in range(12):
        entries, ids = [], [None]
        for at in range(40):
            identity = f"e{at}"
            if rng.random() < 0.25 and len(ids) > 1:
                entries.append(label(identity, rng.choice(ids), rng.choice(ids[1:]), rng.choice(["", "x", 'y"\n', None]), rng.randrange(90)))
            else:
                entries.append(message(identity, rng.choice(ids), rng.randrange(90)))
            ids.append(identity)
        files[f"random{number}"] = entries
    trees(case, files)


def test_deep_branch(case):
    """One long conversation nests two levels for each entry."""
    trees(case, {f"deep{count}": [message(f"e{n}", f"e{n - 1}" if n else None, n) for n in range(count)]
                 for count in (1000, 1022, 1023, 6000)})
