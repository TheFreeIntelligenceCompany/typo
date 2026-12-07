#!/bin/bash
d=$1; cd $d; export PYTHONPATH=src
for i in 1 2 3; do timeout 30 ~/r5/venv/bin/python repro.py | tail -1; echo "repro exit=$?"; done
echo "--- notify remaining:"; grep -n "notify" src/cachetools/_decorator.py
echo "--- diff"; git diff HEAD --stat|tail -5; git diff HEAD -- src | head -40
echo "--- tests"; timeout 300 ~/r5/venv/bin/pytest -q -p no:cacheprovider tests 2>&1|tail -2
