#!/bin/bash
d=$1; cd "$d" || exit 2
export PATH=$HOME/.local/opt/node/bin:$PATH
echo "--- repo tests (node --test)"; node --test 2>&1 | grep -E "^ℹ (tests|pass|fail)"
echo "--- repo type checks (check:type)"; npm run check:type 2>&1 | tail -5; echo "exit=${PIPESTATUS[0]}"
echo "--- hidden runtime tests"; cp ~/parity2/hidden/t4/zz_hidden.test.js tests/zz_hidden.test.js
node --test tests/zz_hidden.test.js 2>&1 | grep -E "^# |^ℹ (tests|pass|fail)|not ok|AssertionError|Error:" | head -30
echo "--- hidden typings test"; cp ~/parity2/hidden/t4/zz_hidden_types.ts tests/zz_hidden_types.ts
npx tsc --ignoreConfig --noEmit --strict --skipLibCheck --module nodenext --moduleResolution nodenext --target es2022 tests/zz_hidden_types.ts 2>&1 | head -10; echo "tsc exit=${PIPESTATUS[0]}"
rm -f tests/zz_hidden.test.js tests/zz_hidden_types.ts
echo "--- docs touched"; git add -N . 2>/dev/null; git diff HEAD --stat -- Readme.md CHANGELOG.md docs | tail -4
echo "--- diffstat"; git diff HEAD --stat | tail -12
