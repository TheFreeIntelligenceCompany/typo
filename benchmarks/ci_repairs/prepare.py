"""Prepare blind repository snapshots and a separate set of upstream test files."""

import argparse
import json
from pathlib import Path
import subprocess

CASES = [
    (
        "positions",
        "40741c4aca50582cc9701ff01504b9e6dcd3396f",
        "testing/test_assertrewrite.py",
        "positions_are_preserved or test_assert or test_boolop",
        "Preserve the original source ranges (line and column start/end) in rewritten assertions so AST-aware debuggers can locate the original expressions. Keep existing assertion explanations working.",
    ),
    (
        "approx",
        "1b474e221d5ced2c8c73924a0087e6e24ab6cd61",
        "testing/python/approx.py",
        "bool or scalar or sequence",
        "Fix pytest.approx so boolean values compare strictly when a boolean is expected, in scalar and structured comparisons. Preserve numeric tolerances and handling of other types.",
    ),
    (
        "fixtures",
        "d489247505a953885a156e61d4473497cbc167ea",
        "testing/python/fixtures.py",
        "parameterized_fixture_caching or fixture_param",
        "Parameterized fixtures are recomputed when distinct parameter objects compare equal. Reuse the cached fixture for equal parameters. Support objects whose equality cannot be interpreted as a boolean; retain existing teardown behavior.",
    ),
    (
        "imports",
        "3d3ec5724c6f76bc07d0631ec8061f26f9ecac4c",
        "testing/test_pathlib.py",
        "ns_import_same_name_directory or import_path",
        "Fix importlib-mode collection when a directory contains a child directory with the same name. Namespace packages and their parent modules must be resolvable without adding the project to sys.path. Preserve existing import modes.",
    ),
]

JINJA_CASES = [
    (
        "macros",
        "2903565262e6c8971e612a2717feb430e284e4ac",
        "tests/test_nativetypes.py",
        "",
        "NativeEnvironment must preserve the native Python return value of a macro when it is the only rendered value, including values that cannot round-trip through Python literal parsing. Preserve concatenation and ordinary Environment behavior.",
    ),
    (
        "inheritance",
        "051df10c7b95b735ee53eeb1e9c8de1eb48ead14",
        "tests/test_inheritance.py",
        "",
        "A required block in template inheritance may contain only whitespace or comments. It currently accepts some executable nodes and then reports the wrong error. Validate at parse time and preserve valid inheritance and overrides.",
    ),
    (
        "awaiting",
        "a150ff749a0347c41e8e353c2ce2063e8f84ab42",
        "tests/test_async.py",
        "",
        "In async-enabled templates, indexing or accessing the result of a filter or function call should work even when the result needs awaiting. Fix the generated code so chained expressions preserve the intended evaluation order.",
    ),
    (
        "pickling",
        "ac3ac6c965462935f2d1c041ed9e28c1926bdfcc",
        "tests/test_pickle.py",
        "",
        "Pickling and restoring an Environment fails on built-in filters with async variants. Make those decorated filters pickleable while preserving their names, callable behavior and sync/async dispatch.",
    ),
]


CLICK_CASES = [
    (
        "wrapping",
        "a46a95c733d0ed72f63cd2915f2bc4a09a7179f9",
        "tests/test_formatting.py",
        "",
        "Help text must keep hyphenated option names and long words intact when wrapping narrow lines. Retain ANSI-aware display widths, indentation, and paragraph preservation.",
    ),
    (
        "inputecho",
        "ac0e297ec2d7d78455a7d18ce306996e668c4a85",
        "tests/test_testing.py",
        "echo_stdin or file_stdin",
        "With echo_stdin=True, CliRunner must echo input bytes 0x04 and 0x1a as ^D and ^Z without passing the control byte to the invoked command. Preserve the underlying stream semantics across read, readline and iteration, and preserve existing behavior when echo is disabled.",
    ),
    (
        "invocation",
        "fdb65f4809719580436acb067410cec64433e5de",
        "tests/test_testing.py",
        "context_settings or color",
        "Add context_settings to CliRunner.invoke. Let callers set context-level settings like color independently of runner options. Per-invocation settings override command defaults without mutating the command, and duplicate keywords should raise the normal argument error.",
    ),
]


def git(repo, *args):
    return subprocess.check_output(["git", "-C", repo, *args])


def prepare(repo, out, cases=CASES):
    out.mkdir(parents=True, exist_ok=True)
    for name, rev, tests, selection, task in cases:
        folder = out / name
        folder.mkdir(exist_ok=True)
        for label, spec in [("parent", rev + "^"), ("gold", rev)]:
            subprocess.run(
                [
                    "git",
                    "-C",
                    repo,
                    "archive",
                    "-o",
                    str((folder / (label + ".tar")).resolve()),
                    spec,
                ],
                check=True,
            )
        (folder / "tests.py").write_bytes(git(repo, "show", rev + ":" + tests))
        (folder / "case.json").write_text(
            json.dumps(
                dict(
                    name=name,
                    parent=git(repo, "rev-parse", rev + "^").decode().strip(),
                    gold=git(repo, "rev-parse", rev).decode().strip(),
                    tests=tests,
                    selection=selection,
                    task=task,
                ),
                indent=2,
            )
            + "\n"
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repo")
    parser.add_argument("out", type=Path)
    parser.add_argument("--jinja")
    parser.add_argument("--click")
    args = parser.parse_args()
    prepare(args.repo, args.out)
    if args.jinja:
        prepare(args.jinja, args.out, JINJA_CASES)

    if args.click:
        prepare(args.click, args.out, CLICK_CASES)
