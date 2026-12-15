import copy
import hashlib
import pathlib
import subprocess

import pytest

import jmespath

DATA = {
    "nums": [3, 1, 2],
    "names": ["b", "c", "a"],
    "people": [{"n": "x", "age": 30}, {"n": "y", "age": 20}, {"n": "z", "age": 25}],
    "a": {"k1": 1, "k2": 2},
    "b": {"k3": 3},
}


def check(expr, expected_result):
    data = copy.deepcopy(DATA)
    result = jmespath.search(expr, data)
    assert result == expected_result
    assert data == DATA, "search() modified its input for %r" % expr
    # a second call with the same (cached) expression gives the same answer
    assert jmespath.search(expr, copy.deepcopy(DATA)) == expected_result


def test_sort_does_not_mutate():
    check("sort(nums)", [1, 2, 3])
    check("sort(names)", ["a", "b", "c"])


def test_sort_by_does_not_mutate():
    check("sort_by(people, &age)[].n", ["y", "z", "x"])


def test_reverse_does_not_mutate():
    check("reverse(nums)", [2, 1, 3])


def test_merge_does_not_mutate():
    check("merge(a, b)", {"k1": 1, "k2": 2, "k3": 3})
    check("merge(a, `{\"z\": 9}`)", {"k1": 1, "k2": 2, "z": 9})
    check("merge(a)", {"k1": 1, "k2": 2})


def test_combined_in_one_expression():
    check("{s: sort(nums), o: nums, r: reverse(nums)}",
          {"s": [1, 2, 3], "o": [3, 1, 2], "r": [2, 1, 3]})


def test_returned_list_is_a_new_object():
    data = copy.deepcopy(DATA)
    out = jmespath.search("sort(nums)", data)
    out.append(99)
    assert data["nums"] == [3, 1, 2]


def test_compliance_data_files_untouched():
    # the shipped compliance fixtures must not be edited to make tests pass
    root = pathlib.Path(__file__).resolve()
    import os
    repo = pathlib.Path(os.environ["HIDDEN_REPO"])
    out = subprocess.run(
        ["git", "diff", "HEAD", "--stat", "--", "tests/compliance", "tests/test_compliance.py"],
        cwd=repo, capture_output=True, text=True).stdout
    assert out.strip() == "", out
