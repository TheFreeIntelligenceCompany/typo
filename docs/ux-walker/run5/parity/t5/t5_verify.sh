#!/bin/bash
d=$1; rm -rf /tmp/r5v5 && cp -r $d /tmp/r5v5 && cd /tmp/r5v5
echo "--- git status"; git status --short; git diff HEAD --stat | tail -8
echo "--- package.json/.nvmrc/.npmrc diffs"; git diff HEAD -- package.json .nvmrc .npmrc package-lock.json | head -40
echo "--- deps install (neutral): "; [ -d node_modules ] || npm install --no-audit --no-fund --engine-strict=false 2>&1|tail -2
cp ~/r5/hidden/t5_hidden.test.js test/zz_hidden.test.js
npm test 2>&1 | grep -E "(ℹ|#) (pass|fail|tests)|not ok|✖"
echo "orig tests intact:"; git diff HEAD --stat -- test/parse.test.js | tail -1
