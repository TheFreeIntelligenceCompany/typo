#!/usr/bin/env bash
# Runs a command as the ordinary `typo` user with an empty environment: no keys from the
# machine, no proxy (so no outside network), Node 24, fd and the warm build folder.
#   bash scripts/cloud/run.sh bash scripts/test_suite.sh < /dev/null
set -euo pipefail
[ -f /opt/typo-env ] || { echo "Run scripts/cloud/setup.sh first." >&2; exit 1; }
exec sudo -u typo env -i "$(cat /opt/typo-env)" HOME=/home/typo USER=typo SHELL=/bin/bash \
  TERM="${TERM:-xterm-256color}" LANG=C.UTF-8 CARGO_HOME=/opt/typo-cargo CARGO_NET_OFFLINE=true \
  CARGO_TARGET_DIR=/opt/typo-target CARGO_INCREMENTAL=0 "$@"
