#!/usr/bin/env bash
# Prepares a Claude Code cloud machine (Ubuntu, root) for building and testing Typo.
# See docs/CLOUD_TESTING.md. Safe to run again; quick when everything is there.
set -euo pipefail
[ "$(uname -s)" = Linux ] && [ "$(id -u)" = 0 ] || { echo "For Linux cloud machines, as root." >&2; exit 1; }
cd "$(dirname "${BASH_SOURCE[0]}")/../.."

# The suite needs an ordinary user (root passes every permission test), fd, ripgrep, tmux and Node 24.
id typo >/dev/null 2>&1 || useradd --create-home --shell /bin/bash typo
if ! command -v rg >/dev/null || ! command -v tmux >/dev/null || ! command -v fdfind >/dev/null || ! command -v ip >/dev/null; then
  apt-get update -qq || true
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq fd-find iproute2 ripgrep tmux >/dev/null
fi
ln -sf "$(command -v fdfind)" /usr/local/bin/fd

node=""
for bin in /opt/node24/bin "$(dirname "$(command -v node || echo /none/node)")"; do
  if [ "$("$bin/node" -p 'process.versions.node.split(".")[0]' 2>/dev/null)" = 24 ]; then node=$bin; break; fi
done
[ -n "$node" ] || { echo "Node 24 not found" >&2; exit 1; }

# The toolchain itself, copied out of /root so that the typo user can run it.
want=$(sed -n 's/^rust-version = "\(.*\)"/\1/p' Cargo.toml)
have=$(rustc --version 2>/dev/null | cut -d' ' -f2 || true)
if [ "$(printf '%s\n' "$want" "${have:-0}" | sort -V | head -1)" != "$want" ]; then
  rustup toolchain install stable --profile minimal
  rustup default stable
fi
rust=$(rustc --print sysroot)
case $rust in
  /root/*) mkdir -p /opt/typo-rust; cp -a "$rust/." /opt/typo-rust/; chmod -R a+rX /opt/typo-rust; rust=/opt/typo-rust ;;
esac

# Crates are fetched here, with the network; run.sh has none.
mkdir -p /opt/typo-cargo /opt/typo-target
CARGO_HOME=/opt/typo-cargo "$rust/bin/cargo" fetch --locked --quiet
chown -R typo: /opt/typo-cargo /opt/typo-target
echo "PATH=$rust/bin:$node:/usr/local/bin:/usr/bin:/bin" > /opt/typo-env
sudo -u typo git config --global --replace-all safe.directory '*'

# Prove what the suite relies on, then compile once so that the saved machine starts warm.
bash scripts/cloud/run.sh bash -c '
  [ "$(id -un)" = typo ] && [ "$(node -p "process.versions.node.split(\".\")[0]")" = 24 ] || exit 1
  ! env | grep -qE "^(AWS_|ANTHROPIC_|OPENAI_|GH_|GITHUB_|HTTPS?_PROXY|https?_proxy)" || { echo "keys leaked into run.sh" >&2; exit 1; }
  if tail -n +3 /proc/net/dev | grep -qv "^ *lo:"; then echo "run.sh can reach the network" >&2; exit 1; fi
  fd --version; rg --version | head -1; tmux -V; rustc --version; [ -r Cargo.toml ]'
bash scripts/cloud/run.sh cargo build --locked
echo "Typo cloud machine ready"
