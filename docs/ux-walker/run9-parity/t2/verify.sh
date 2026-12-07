#!/bin/bash
# usage: verify.sh <repo dir>   (runs on the Studio)
d=$1; cd "$d" || exit 2
export GOFLAGS=-mod=mod GOTOOLCHAIN=local
echo "--- repo tests (-race), before hidden file is added"
go test -race -count=1 -timeout 300s ./... 2>&1 | tail -5
rm -f zz_hidden_test.go
echo "--- hidden (go test -race, hidden file copied in as zz_hidden_test.go)"
cp ~/parity2/hidden/t2/hidden_test.go zz_hidden_test.go
go test -race -count=1 -timeout 120s -run 'TestHidden' . 2>&1 | tail -25
rm -f zz_hidden_test.go
echo "--- diffstat"; git add -N . 2>/dev/null; git diff HEAD --stat | tail -8
