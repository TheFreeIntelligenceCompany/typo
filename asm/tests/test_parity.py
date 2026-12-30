"""PARITY.md lists everything in the Rust sources, and every claim names its evidence."""
import re
import sys

from support import ASM, same


def test_ledger(case):
    result = case.run(sys.executable, f"{ASM}/scripts/parity.py", "--check")
    assert result.code == 0, result.out.decode()


def test_named_tests_exist(case):
    """A `done` row that names a test names one that is there."""
    ledger = open(f"{ASM}/PARITY.md").read()
    for file, function in re.findall(r"`(\w+):(\w+)`", ledger):
        source = open(f"{ASM}/tests/test_{file}.py").read()
        same(f"def test_{function}(" in source, True, f"{file}:{function}")
