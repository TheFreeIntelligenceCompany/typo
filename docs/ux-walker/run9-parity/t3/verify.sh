#!/bin/bash
d=$1; cd "$d" || exit 2
export PATH=$HOME/.cargo/bin:$PATH
echo "--- repo tests"; cargo test 2>&1 | grep -E "^test result|FAILED|panicked|^error" | head -20
echo "--- hidden"; cp ~/parity2/hidden/t3/zz_hidden.rs tests/zz_hidden.rs
cargo test --test zz_hidden 2>&1 | grep -E "^test |^test result|panicked|^error" | head -20
rm -f tests/zz_hidden.rs
echo "--- diffstat"; git add -N . 2>/dev/null; git diff HEAD --stat | tail -8
