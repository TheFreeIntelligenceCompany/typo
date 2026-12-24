#!/usr/bin/env bash
# Every test, once. A test that fails is run again on its own: the terminal tests wait
# for text on a clock, and a busy build machine can be too slow for all of them at once.
# A test that also fails alone, or a run that fails for any other reason, fails the build.
set -uo pipefail
log=$(mktemp)
cargo test --locked --no-fail-fast 2>&1 | tee "$log" && exit 0
failed=$(sed -n 's/^test \([^ ]*\) \.\.\. FAILED.*$/\1/p' "$log" | sort -u)
count=$(grep -c . <<<"$failed")
started=$(grep -cE '^running [0-9]+ tests?' "$log")
ended=$(grep -c '^test result: ' "$log")
# Failures the results count, against failures whose names could be read.
reported=$(sed -n 's/^test result: .* \([0-9][0-9]*\) failed;.*/\1/p' "$log" | awk '{s+=$1} END {print s+0}')
named=$(grep -cE '^test [^ ]+ \.\.\. FAILED' "$log")
# Test programs that failed, against those that failed because of a test.
programs=$(grep -c 'test failed, to rerun' "$log")
results=$(grep -c '^test result: FAILED' "$log")
# Nothing named (it did not compile), a test program that crashed, or too much to blame on speed.
if [ "$count" -eq 0 ] || [ "$count" -gt 5 ] || [ "$started" -ne "$ended" ] \
  || [ "$reported" -ne "$named" ] || [ "$programs" -gt "$results" ]; then
  echo "::error::$count tests failed"
  exit 1
fi
while read -r name; do
  if cargo test --locked "$name" -- --exact 2>&1 </dev/null | tee "$log" && grep -q "^test $name \.\.\. ok" "$log"; then
    echo "::warning::$name failed with the others running and passed alone"
  else
    echo "::error::$name fails alone too"
    exit 1
  fi
done <<<"$failed"
