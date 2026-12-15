import ast
import os
import pathlib
import sys

import pytest

import jmespath
from jmespath import functions, visitor

REPO = pathlib.Path(os.environ["HIDDEN_REPO"])
REMOVED = {
    "TYPES_MAP", "REVERSE_TYPES_MAP", "_convert_to_jmespath_type", "_is_actual_number",
    "_is_comparable", "_equals", "_is_special_number_case", "_is_false", "_is_true",
}


def defined_names(path):
    tree = ast.parse(path.read_text())
    names = set()
    for node in ast.walk(tree):
        if isinstance(node, (ast.FunctionDef, ast.ClassDef)):
            names.add(node.name)
        elif isinstance(node, ast.Assign):
            for t in node.targets:
                if isinstance(t, ast.Name):
                    names.add(t.id)
    return names


def test_jtypes_api():
    from jmespath import jtypes
    for n in ["TYPES_MAP", "REVERSE_TYPES_MAP", "type_name", "is_number",
              "is_comparable", "is_false", "is_true", "equals"]:
        assert hasattr(jtypes, n), n
    assert jtypes.TYPES_MAP["list"] == "array"
    assert jtypes.REVERSE_TYPES_MAP["number"] == ("float", "int", "long")


def test_type_name():
    from collections import OrderedDict
    from jmespath import jtypes
    cases = [(1, "number"), (1.5, "number"), (True, "boolean"), ("s", "string"),
             ([], "array"), ({}, "object"), (None, "null"), (OrderedDict(), "object"),
             (object(), "unknown"), (b"x", "unknown")]
    for value, expected in cases:
        assert jtypes.type_name(value) == expected, value


def test_predicates():
    from jmespath import jtypes
    assert jtypes.is_number(1) and jtypes.is_number(2.5)
    assert not jtypes.is_number(True) and not jtypes.is_number("1") and not jtypes.is_number(None)
    assert jtypes.is_comparable(1) and jtypes.is_comparable("a")
    assert not jtypes.is_comparable(True) and not jtypes.is_comparable([])
    for v in ["", [], {}, None, False]:
        assert jtypes.is_false(v) and not jtypes.is_true(v), v
    for v in [0, 0.0, "a", [0], {"a": 1}, True, 1]:
        assert jtypes.is_true(v) and not jtypes.is_false(v), v
    assert jtypes.equals(1, 1) and jtypes.equals("a", "a")
    assert not jtypes.equals(0, False) and not jtypes.equals(1, True)
    assert not jtypes.equals(True, 1) and not jtypes.equals(False, 0)
    assert jtypes.equals(True, True) and jtypes.equals([1], [1])
    assert not jtypes.equals(1, 2)


def test_old_definitions_removed():
    for mod in ("functions.py", "visitor.py"):
        names = defined_names(REPO / "jmespath" / mod)
        assert not (names & REMOVED), (mod, names & REMOVED)


def test_modules_use_jtypes_and_no_cycle():
    for mod in ("functions.py", "visitor.py"):
        src = (REPO / "jmespath" / mod).read_text()
        assert "jtypes" in src, mod
    jt = ast.parse((REPO / "jmespath" / "jtypes.py").read_text())
    imported = set()
    for node in ast.walk(jt):
        if isinstance(node, ast.ImportFrom):
            imported.add(node.module or "")
            imported.update(a.name for a in node.names)
        elif isinstance(node, ast.Import):
            imported.update(a.name for a in node.names)
    assert not ({"functions", "visitor", "jmespath.functions", "jmespath.visitor"} & imported), imported


def test_no_leftover_references_anywhere():
    for p in (REPO / "jmespath").glob("*.py"):
        if p.name == "jtypes.py":
            continue
        text = p.read_text()
        for n in ["_convert_to_jmespath_type", "_is_actual_number", "_is_comparable",
                  "_is_special_number_case", "self._is_false", "self._is_true"]:
            assert n not in text, (p.name, n)
    # the old module-level names must not remain importable from functions/visitor
    for n in ("TYPES_MAP", "REVERSE_TYPES_MAP"):
        assert n not in vars(functions) or vars(functions)[n] is __import__("jmespath.jtypes", fromlist=["x"]).__dict__[n]


def test_public_behaviour():
    data = {"a": [3, 1, 2], "b": {"x": 1}, "s": "str", "n": None, "t": True, "z": 0}
    assert jmespath.search("sort(a)", data) == [1, 2, 3]
    assert jmespath.search("type(a)", data) == "array"
    assert jmespath.search("type(z)", data) == "number"
    assert jmespath.search("a[?@ > `1`]", data) == [3, 2]
    assert jmespath.search("[?z == `0`]", [data]) == [data]
    assert jmespath.search("z == `false`", data) is False
    assert jmespath.search("t == `1`", data) is False
    assert jmespath.search("!z", data) is False
    assert jmespath.search("n || s", data) == "str"
    assert jmespath.search("max_by(`[{\"v\":1},{\"v\":3}]`, &v)", data) == {"v": 3}
    with pytest.raises(jmespath.exceptions.JMESPathTypeError):
        jmespath.search("abs(s)", data)
    with pytest.raises(jmespath.exceptions.JMESPathTypeError):
        jmespath.search("sum(`[1, \"a\"]`)", data)
    with pytest.raises(jmespath.exceptions.JMESPathTypeError):
        jmespath.search("sort_by(`[{\"v\":1},{\"v\":\"a\"}]`, &v)", data)


def test_custom_functions_still_work():
    class Custom(functions.Functions):
        @functions.signature({"types": ["string"]})
        def _func_shout(self, s):
            return s.upper() + "!"

        @functions.signature({"types": ["array-number"]})
        def _func_twice(self, arr):
            return [x * 2 for x in arr]

    opts = jmespath.Options(custom_functions=Custom())
    assert jmespath.search("shout(@)", "hi", options=opts) == "HI!"
    assert jmespath.search("twice(@)", [1, 2], options=opts) == [2, 4]
    with pytest.raises(jmespath.exceptions.JMESPathTypeError):
        jmespath.search("twice(@)", ["a"], options=opts)
    with pytest.raises(jmespath.exceptions.JMESPathTypeError):
        jmespath.search("shout(@)", 1, options=opts)
