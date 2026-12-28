#!/bin/bash
# usage: go9.sh <t1..t5> <typo|cc>   fresh clone of the task's base commit; key never in argv
t=$1; h=$2
declare -A REPO=( [t1]=jmespath.py [t2]=go-cache [t3]=semver [t4]=commander.js [t5]=jmespath.py )
d=$HOME/parity2/run/$t-$h; l=$HOME/parity2/logs/$t-$h
rm -rf "$d" "$l"; mkdir -p "$l" "$(dirname "$d")"
git clone -q -b base-$t "$HOME/parity2/base/${REPO[$t]}" "$d"
[ $t = t4 ] && cp -R "$HOME/parity2/base/commander.js/node_modules" "$d/node_modules"
export TASK_PROMPT="$(cat $HOME/parity2/prompts/$t.txt)"
BASEPATH=$HOME/pybin:$HOME/.local/opt/node/bin:$HOME/.local/bin:/opt/homebrew/bin:$HOME/.cargo/bin:$HOME/.local/opt/go/bin:$HOME/go/bin:/usr/bin:/bin:/usr/sbin:/sbin
cd "$d"; start=$(date +%s); echo "start=$(date -u +%T)" > $l/meta
if [ $h = typo ]; then
  A=$HOME/parity2/agent-$t; rm -rf $A; mkdir -p $A
  timeout 1200 env -i HOME=$HOME PATH=$BASEPATH GOTOOLCHAIN=local TASK_PROMPT="$TASK_PROMPT" PI_CODING_AGENT_DIR=$A TYPO_AGENT_DIR=$A TYPO_SKIP_ONBOARDING=1 \
    bash -c 'export OPENROUTER_API_KEY="$(cat ~/.keys/openrouter)"; exec ~/develop/typo-r5/target/debug/typo -p --mode json --provider openrouter --model anthropic/claude-sonnet-5 "$TASK_PROMPT"' </dev/null > $l/typo.jsonl 2> $l/typo.err
else
  timeout 1200 env -i HOME=$HOME PATH=$BASEPATH GOTOOLCHAIN=local TASK_PROMPT="$TASK_PROMPT" ANTHROPIC_BASE_URL=https://openrouter.ai/api ANTHROPIC_API_KEY= \
    bash -c 'export ANTHROPIC_AUTH_TOKEN="$(cat ~/.keys/openrouter)"; exec claude -p --model anthropic/claude-sonnet-5 --output-format json --dangerously-skip-permissions "$TASK_PROMPT"' > $l/cc.json 2> $l/cc.err </dev/null
fi
echo "exit=$? wall=$(( $(date +%s)-start ))s end=$(date -u +%T)" >> $l/meta
export PATH=$BASEPATH
bash $HOME/parity2/hidden/$t/verify.sh "$d" > $l/verify.txt 2>&1
git -C "$d" add -N . 2>/dev/null; git -C "$d" diff HEAD > $l/diff.patch
