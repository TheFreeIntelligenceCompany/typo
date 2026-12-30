#!/usr/bin/env python3
"""Runs the tests in this folder against the real executable (`make test`).

Every function `test_*` in every `test_*.py` runs with its own `Case`: a new empty HOME and
working folder, removed afterwards. Arguments select tests by a part of "file:function".
A test that cannot run raises support.Skip with the reason; skips are listed, never hidden.
"""
import concurrent.futures
import importlib
import os
import sys
import time
import traceback

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True
import support  # noqa: E402


def run(name, function):
    started = time.monotonic()
    with support.Case(name) as case:
        try:
            function(case)
            result, detail = "ok", ""
        except support.Skip as reason:
            result, detail = "skipped", str(reason)
        except Exception:
            result, detail = "FAILED", traceback.format_exc()
    return name, result, detail, time.monotonic() - started


def main():
    wanted = sys.argv[1:]
    tests = []
    for file in sorted(os.listdir(HERE)):
        if file.startswith("test_") and file.endswith(".py"):
            module = importlib.import_module(file[:-3])
            for key, value in vars(module).items():
                name = f"{file[5:-3]}:{key[5:]}"
                if key.startswith("test_") and callable(value) and (not wanted or any(w in name for w in wanted)):
                    tests.append((name, value))
    if not tests:
        sys.exit("No test matches.")
    counts = {"ok": 0, "skipped": 0, "FAILED": 0}
    with concurrent.futures.ThreadPoolExecutor(os.cpu_count() or 1) as pool:
        for name, result, detail, seconds in pool.map(lambda test: run(*test), tests):
            counts[result] += 1
            print(f"{result:8}{name}  {seconds:.2f}s")
            if detail:
                print("    " + detail.rstrip().replace("\n", "\n    "))
    print(f"{counts['ok']} passed, {counts['FAILED']} failed, {counts['skipped']} skipped")
    sys.exit(1 if counts["FAILED"] else 0)


main()
