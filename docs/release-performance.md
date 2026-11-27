# Release performance and provenance — item 10 evidence

Owner 10 of [remaining-parity-work.md](remaining-parity-work.md): prepare and
validate the benchmark harness now; after integration, benchmark official Pi
and the actual release artifacts on the same host with the same inputs.
Credit: independent Rust port by dennisonbertram of Pi 1.0.0 by Mario
Zechner and the Pi contributors.

## Harness (new in this change)

`benchmarks/release.py` is the single release runner. It supersedes running
`cli.py` + `extended.py` separately for release numbers (both remain for
their existing checks). For each of five workloads it runs one discarded
warmup plus N measured repetitions per binary, alternating order, with an
isolated profile per invocation and identical fixture inputs:

| Workload | Input | `--runs` class |
| --- | --- | --- |
| `version` | `--version` | small (default 11) |
| `html-export` | 1,000-message session → validated HTML export | small |
| `rpc-startup` | RPC start + `get_state` + exit | small |
| `large-resume` | 20,000-message session, RPC `get_state` + `get_messages` | heavy (default 5) |
| `loopback-tool-turn` | Loopback OpenAI-compatible provider: `read` tool, then final text | heavy |

Every workload validates its own output before a sample counts (version
shape, exported transcript equality, RPC state, resumed message count and
last text, one successful `read`, final text, exactly two provider calls).
Wall time is measured without a wrapper; `--peak-rss` adds a separate pass
under `/usr/bin/time` so the wrapper never inflates timing. The JSON
manifest (`--json`) records, per workload and binary: repetitions, raw
samples, median, mean, sample stdev, min, max, p95, and CV%; plus both
binaries' SHA-256, size, format/architecture, and `--version`, the host
platform, the candidate source revision, dirty-tree state, and a GitHub
existence check for that revision. A candidate median slower or heavier
than the reference is printed as `REGRESSION`; `--baseline <prior.json>`
also flags a candidate median that regresses more than
`--regression-threshold-pct` (default 10%) versus the prior candidate.
`--fail-on-regression` makes that exit 3. Pure helpers are unit-tested in
`benchmarks/test_release.py`; `benchmarks/verify_release.py` now also
parse-checks `release.py`.

## Validation run (harness proof — NOT final release numbers)

Date/host: 2026-11-27, Darwin 25.6.0 arm64, Apple M1 Pro (8 cores), Rust
1.92.0, Python 3.14.7. Load averages ~7 during the run with sibling
worktrees building, so wall times are far above the quiet-machine medians
in `HANDOFF.md`; treat this run only as proof the harness measures,
validates, and binds provenance correctly.

```sh
python3 -m unittest benchmarks.test_release benchmarks.test_verify_release  # 10 tests, OK
python3 benchmarks/verify_release.py /tmp/pi-v100-darwin-reference/pi/pi \
  /Users/dennison/develop/pi-port/target/release/pi-port \
  --candidate-revision 74acea4a22954981a0ab93d840508980b963b27d \
  --json /tmp/pi-release-gate.json   # PASS (2 warnings, below)
python3 benchmarks/release.py /tmp/pi-v100-darwin-reference/pi/pi \
  /Users/dennison/develop/pi-port/target/release/pi-port \
  --runs 3 --runs-heavy 2 --peak-rss \
  --candidate-revision 74acea4a22954981a0ab93d840508980b963b27d \
  --json /tmp/pi-release-validation.json
```

Candidate caveat: disk was exhausted mid-build by concurrent worktrees
(121 MiB free), so no fresh candidate could be built from `74acea4` in
this worktree; the validation candidate is the coordinator tree's existing
release binary (built 12:29, before `74acea4`), SHA-256
`9d4d5837ef8bf0494850dbe0b53ee929d9ee80ba01af2bd6b86ce1dab37e7b9f`. Its
numbers prove harness correctness only and must not be quoted as
`74acea4` performance.

Validation medians (3 small / 2 heavy repetitions; full raw samples and
spread in `/tmp/pi-release-validation.json`): version wall 2977.68 →
132.86 ms (22.4×), peak RSS 117.88 → 7.00 MiB; html-export 2363.33 →
135.04 ms (17.5×), 105.75 → 12.02 MiB; rpc-startup 4276.88 → 227.55 ms
(18.8×), 125.38 → 13.53 MiB; large-resume 3131.82 → 854.10 ms (3.7×),
143.54 → 115.91 MiB. No regression flags. Reference: official Pi 1.0.0,
76,787,810 bytes, SHA-256
`64abe2cd05b1ebab085934ce8bd31c49e26ac4e2aa658739d8f5100235ebe0a8`.

`loopback-tool-turn` is BLOCKED in this sandbox: binding 127.0.0.1 raises
`PermissionError: [Errno 1] Operation not permitted`, and unsandboxed
execution was denied (approval prompts disabled). The harness records it
as a failure and exits 1; the coordinator must run it where loopback binds
are permitted. The same block is recorded in `RELEASE_AUDIT.md`.

Gate warnings (pre-existing, owner review): candidate `--version` prints
`0.1.0` vs Pi `1.0.0` (project versioning); `Cargo.toml` has no
`repository`/`homepage` field.

## Source SHA on GitHub

Start revision `74acea4a22954981a0ab93d840508980b963b27d` verified present
on GitHub: `gh api repos/dennisonbertram/pi-port/commits/74acea4a…` returns
that SHA ("test(packaging): verify packaged docs layouts at executable
level"); the harness performs the same check and records
`github_found=true`. At validation time `origin/main` (`ls-remote`) was
`d0264170c543ec4455760139d0d28912c02c41a9`, ahead of the start revision —
integration is proceeding under the coordinator, so final artifacts will
be built from a later integrated SHA, not from `74acea4`.

## Windows (coordinator-owned; recorded, not dispatched)

GitHub Actions run
[46045179417](https://github.com/dennisonbertram/pi-port/actions/runs/46045179417)
(`platform-matrix`, head `b9edcc37b98460750fa61629796943b0416edeca`)
concluded **cancelled**: `macos-arm64-native` failed in the Cargo test
step, the Linux and Windows native jobs were cancelled during `cargo
test`, and only `windows-gnu-cross-check` (compile-only) succeeded. It is
not a native Windows pass. No new dispatch was made from this worktree;
native CI and interactive Windows checks remain the coordinator's, per
[platform-verification.md](platform-verification.md).

## Final rerun (required after integration, on a quiet host)

Final benchmarks require the final integrated artifacts. The coordinator
builds once from the integrated SHA, then, on one host with load ≪ cores:

```sh
cargo build --locked --release
python3 benchmarks/verify_release.py /tmp/pi-v100-darwin-reference/pi/pi \
  target/release/pi-port --candidate-revision "$(git rev-parse HEAD)" \
  --strict --json /tmp/pi-release-manifest.json
python3 benchmarks/release.py /tmp/pi-v100-darwin-reference/pi/pi \
  target/release/pi-port --runs 11 --runs-heavy 5 --peak-rss \
  --candidate-revision "$(git rev-parse HEAD)" --require-github \
  --json /tmp/pi-release-benchmark.json
```

Report from the manifest only: repetitions, raw spread, both SHA-256
hashes, the integrated source SHA with its GitHub check, and any
`REGRESSION` lines. Outstanding dependencies: (1) integrated final
artifacts, (2) a loopback-capable host for `loopback-tool-turn`,
(3) disk headroom for the single release build, (4) native Windows CI
from run 46045179417's successor, dispatched by the coordinator.

## November 27 integrated macOS arm64 build

Both binaries ran on the same macOS arm64 workstation while parity workers were active. Values are medians after one discarded warmup per binary. The source checkout was `56fbd52`, which has the same Rust sources, manifest and lockfile as the recorded candidate revision `2f360a4`. Compare these measurements again on the release revision and on an idle host. The fixture uses a loopback model, so the turn timings exclude remote inference latency.

| Workload | Runs | Pi 1.0.0 time (ms) | Rust time (ms) | Pi peak RSS (MiB) | Rust peak RSS (MiB) |
|---|---:|---:|---:|---:|---:|
| Version | 5 | 334.86 | 11.73 | 121.91 | 7.02 |
| HTML export | 5 | 278.84 | 14.57 | 129.27 | 11.89 |
| RPC startup and get_state | 5 | 297.67 | 15.66 | 138.55 | 13.55 |
| Resume and read 20,000 messages | 3 | 356.40 | 110.27 | 179.69 | 117.83 |
| Loopback tool turn | 3 | 338.38 | 71.04 | 146.28 | 12.20 |

The release executable was 26,749,520 bytes. Its SHA-256 was `571a279420b3da4ea4ed09f816e5aef7c2d7da3989ea733ed5564f720798635c`. The official Pi executable was 76,787,810 bytes with SHA-256 `64abe2cd05b1ebab085934ce8bd31c49e26ac4e2aa658739d8f5100235ebe0a8`. The full run manifest, including raw samples, is in [the benchmark results](../benchmarks/results/macos-arm64-2f360a4.json).
