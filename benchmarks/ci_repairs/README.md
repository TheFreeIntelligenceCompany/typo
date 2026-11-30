# Reproduce the CI repair workload

The scripts require Python 3 and Linux Docker with cgroup v2. On Apple silicon use a native ARM64 Linux VM. Snapshot and grade the public upstream code independently of any API account:

```sh
git clone --depth=450 --branch 8.3.5 https://github.com/pytest-dev/pytest.git /tmp/repair-pytest
git clone --depth=300 --branch 3.1.4 https://github.com/pallets/jinja.git /tmp/repair-jinja
git init -q /tmp/repair-click
git -C /tmp/repair-click fetch --depth=64 https://github.com/pallets/click.git 08b803cf32ceb2ae6a772c62d5da42757a897d44
suite=benchmarks/ci_repairs
python3 "$suite/prepare.py" /tmp/repair-pytest /tmp/repair-fixtures --jinja /tmp/repair-jinja --click /tmp/repair-click
docker build --target grader -t repair-grader "$suite"
python3 "$suite/replay.py" /tmp/repair-fixtures --image repair-grader --results docs/evaluation/ci-repairs
```

To run new live trials, build the full Dockerfile as `typo-ci-repair:2`. It installs Codex 0.172.0 and Claude Code 2.1.332. For the worker architecture, supply the official extracted [Pi 1.7.0 release](https://github.com/earendil-works/pi/releases/tag/v1.7.0) directory and the OpenCode 2.2.7 binary from the platform-specific `@opencode/cli-linux-ARCH` npm package. Build Typo with `cargo build --locked --release` inside Linux. The initial Typo revision was `043501f030d08974d229b8984bdb8eae1c994c11`. Use a fresh result directory for each batch.

The worker network has no route to the internet. Only the gateway joins both that network and Docker's ordinary egress network. Provide the benchmark credential to the gateway on stdin. No host ports or runner credentials are passed to the agents.

```sh
docker build -t typo-ci-repair:2 "$suite"
docker network create --internal typo-eval-private
docker create -i --name repair-model -v "$PWD/$suite/gateway.py:/gateway.py:ro" typo-ci-repair:2 python -u /gateway.py
docker network connect --alias inference typo-eval-private repair-model
docker start repair-model
# In another terminal, supply the credential without echoing it or adding it to a command line.
python3 -c 'import getpass,subprocess; subprocess.run(["docker","attach","--sig-proxy=false","repair-model"],input=(getpass.getpass("OpenRouter key: ")+"\n").encode())'
```

```sh
python3 "$suite/run.py" --arm pi --image typo-ci-repair:2 --fixtures /tmp/repair-fixtures \
  --typo /absolute/path/to/typo --opencode /absolute/path/to/opencode --pi /absolute/path/to/pi-directory \
  --gateway-container repair-model --out /tmp/repair-evidence/pi-6g \
  --memory 6g --width 8 --cases positions,macros,fixtures,awaiting,imports,inheritance,approx,pickling
python3 "$suite/replay.py" /tmp/repair-fixtures --results /tmp/repair-evidence --image repair-grader --record
docker rm -f repair-model
docker network rm typo-eval-private
```

Use `--arm typo|pi|opencode|claude|codex` to choose the CLI. Each agent can use its ordinary tools, edit its own source tree, and run local tests. No candidate receives the gold snapshot, upstream test overlay or source history. Only source changes are exported. Host-side graders overlay the untouched upstream tests on a fresh checkout. Raw model transcripts stay local. The timing log stores the route, request interval and HTTP status without recording prompts or keys.


### Attribute worker memory

Add `--profile` to sample Linux proportional set size (PSS) about four times a second during execution. The harness category contains only the launched CLI processes. Other processes under each job's private UID are grouped by their Linux process name. PSS apportions shared resident pages across processes. The same sample records total cgroup memory and its anonymous, file and kernel categories. Process PSS overlaps with the cgroup categories; adding these two accounting views double-counts memory. Profiling enables SYS_PTRACE for the root observer to read other UIDs' `smaps_rollup`; the measured CLI processes run unprivileged. Short-lived processes can disappear between reads.
