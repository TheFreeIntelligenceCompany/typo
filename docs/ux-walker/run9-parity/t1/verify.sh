#!/bin/bash
d=$1; cd "$d" || exit 2
export PYTHONPATH=. HIDDEN_REPO="$d"
echo "--- hidden"; ~/parity2/venv/bin/python -m pytest -q -p no:cacheprovider ~/parity2/hidden/t1/hidden_test.py 2>&1 | tail -12
echo "--- repo tests"; ~/parity2/venv/bin/python -m pytest -q -p no:cacheprovider tests 2>&1 | tail -3
echo "--- tests/ files touched (non-new)"; git diff HEAD --stat -- tests | tail -5
echo "--- diffstat"; git add -N . 2>/dev/null; git diff HEAD --stat | tail -8
