#!/bin/bash
d=$1; cd $d; export PYTHONPATH=src
echo "--- hidden"; ~/r5/venv/bin/pytest -q -p no:cacheprovider ~/r5/hidden/t1_hidden.py 2>&1|tail -12
echo "--- repo tests"; ~/r5/venv/bin/pytest -q -p no:cacheprovider tests 2>&1|tail -2
echo "--- diffstat"; git add -N . 2>/dev/null; git diff HEAD --stat|tail -8
echo "--- docs/changes touched?"; git diff HEAD --stat -- docs CHANGES.rst README.md|tail -4
echo "--- new tests mention refresh?"; grep -c refresh tests/test_itsdangerous/*.py
