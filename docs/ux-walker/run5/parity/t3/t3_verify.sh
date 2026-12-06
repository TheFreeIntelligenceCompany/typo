#!/bin/bash
d=$1; cd $d; export PYTHONPATH=.
echo "--- tests"; ~/r5/venv/bin/pytest -q -o addopts="" -p no:cacheprovider 2>&1|tail -1
echo "--- remaining os.path in cookiecutter/ (should be 0):"; grep -rn "os\.path" cookiecutter | wc -l
echo "--- files changed"; git diff HEAD --stat | tail -3
echo "--- tests dir changed? (should be none)"; git diff HEAD --stat -- tests | tail -2
echo "--- pathlib imports:"; grep -rln "pathlib" cookiecutter | wc -l
echo "--- end-to-end cookiecutter run"; rm -rf /tmp/r5_out; ~/r5/venv/bin/python -m cookiecutter tests/fake-repo-pre --no-input -o /tmp/r5_out 2>&1|tail -2; ls /tmp/r5_out
