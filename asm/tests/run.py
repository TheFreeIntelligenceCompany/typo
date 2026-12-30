#!/usr/bin/env python3
"""Runs the tests in this folder against the real executable (`make test`).

Every function `test_*` in every `test_*.py` runs with its own `Case`: a new empty HOME and
working folder, removed afterwards. Arguments select tests by a part of "file:function".
Tests of whole turns (turns.whole) run one after the other in a folder of one name,
beside the others. A test that cannot run raises support.Skip with the reason; skips are listed, never hidden.
"""
import concurrent.futures
import importlib
import os
import sys
import tempfile
import time
import traceback

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True
import support  # noqa: E402


def run(name, function, root=None):
    started = time.monotonic()
    with support.Case(name, root) as case:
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
    # its name is part of what the model reads, so it is the same in every run if it can be
    folder = f"{os.path.realpath(tempfile.gettempdir())}/typo-asm-turn"
    if os.path.lexists(folder):
        folder = tempfile.mktemp(prefix="typo-asm-turn-")
    with (concurrent.futures.ThreadPoolExecutor(os.cpu_count() or 1) as pool, concurrent.futures.ThreadPoolExecutor(1) as single):
        running = [single.submit(run, name, function, folder) if getattr(function, "whole", False)
                   else pool.submit(run, name, function) for name, function in tests]
        for future in running:
            name, result, detail, seconds = future.result()
            counts[result] += 1
            print(f"{result:8}{name}  {seconds:.2f}s", flush=True)
            if detail:
                print("    " + detail.rstrip().replace("\n", "\n    "), flush=True)
    print(f"{counts['ok']} passed, {counts['FAILED']} failed, {counts['skipped']} skipped")
    sys.exit(1 if counts["FAILED"] else 0)


main()
