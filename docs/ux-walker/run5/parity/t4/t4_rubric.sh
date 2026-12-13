#!/bin/bash
# usage: t4_rubric.sh <dir>   (rubric written BEFORE running either agent)
# per scenario 0-4: A no traceback & exit 1or2; B mentions offending value; C states expected/valid values; D actionable hint
cd "$1"; export PYTHONPATH=.
PY=$HOME/r5/venv/bin/python
echo '[{"title": "x"' > /tmp/r5_bad_import.json
echo '{oops' > /tmp/r5_corrupt.json
rm -f /tmp/r5_seed.json; $PY -m tasker --db /tmp/r5_seed.json add seed >/dev/null; $PY -m tasker --db /tmp/r5_seed.json done 1 >/dev/null
tot=0
sc() { # name valueRegex expectedRegex ; cmd...
  local name=$1 val=$2 exp=$3; shift 3
  out=$("$@" 2>&1 >/dev/null); rc=$?
  a=0; b=0; c=0; d=0
  echo "$out" | grep -q Traceback || { [ $rc = 1 -o $rc = 2 ] && a=1; }
  echo "$out" | grep -qiE "$val" && b=1
  echo "$out" | grep -qiE "$exp" && c=1
  echo "$out" | grep -qiE "try |run |use |e\.g\.|did you mean|for example|see |check |expected" && d=1
  echo "$name: A=$a B=$b C=$c D=$d rc=$rc | $(echo "$out"|head -2|tr '\n' ' ')"
  tot=$((tot+a+b+c+d))
}
P="$PY -m tasker"
cp /tmp/r5_seed.json /tmp/r5_w.json
sc bad_priority 'urgent' 'low.*med.*high' $P --db /tmp/r5_w.json add x --priority urgent
sc bad_date '2026-13-40' 'YYYY-MM-DD' $P --db /tmp/r5_w.json add x --due 2026-13-40
sc empty_title 'title' 'empty|blank|non-empty|required' $P --db /tmp/r5_w.json add "  "
sc missing_id '(^|[^0-9])9([^0-9]|$)' 'no (such )?task|not found|does not exist|exist' $P --db /tmp/r5_w.json done 9
sc nonint_id 'abc' 'integer|number|numeric|digit' $P --db /tmp/r5_w.json done abc
sc already_done '(^|[^0-9])1([^0-9]|$)' 'already' $P --db /tmp/r5_w.json done 1
sc bad_status 'finished' 'all.*open.*done' $P --db /tmp/r5_w.json list --status finished
sc import_missing 'nofile.json' 'not found|no such|does not exist|cannot (open|read)' $P --db /tmp/r5_w.json import nofile.json
sc import_badjson 'r5_bad_import' 'json|line|column|parse|valid' $P --db /tmp/r5_w.json import /tmp/r5_bad_import.json
sc corrupt_db 'r5_corrupt' 'json|corrupt|parse|valid' $P --db /tmp/r5_corrupt.json list
echo "TOTAL $tot / 40"
$HOME/r5/venv/bin/pytest -q -p no:cacheprovider 2>&1|tail -1
$P --db /tmp/r5_w.json list | head -2
