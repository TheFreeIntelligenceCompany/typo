# Release audit — item 7 (benchmarks, packaging, attribution)

Baseline commit: `ce40c7680b04102d40ee7406d6f05d185101a961` (branch
`muse/20261127-104814/release-audit`, identical to local `origin/main` and
`main` at audit time). Reference: official Pi 1.0.0 standalone executable at
`/tmp/pi-v100-darwin-reference/pi/pi` (`--version` prints `1.0.0`). Pinned
upstream test source: `/tmp/pi-v100-upstream-tests.5aFxGZ`
(`packages/coding-agent/package.json` reports version `1.0.0`, name
`@earendil-works/pi-coding-agent`, repository
`git+https://github.com/earendil-works/pi.git`).

Environment for every number below: Darwin 25.6.0 arm64, Apple M1 Pro,
Rust 1.92.0, Python 3.14.7, Node v24.21.0, 2026-11-27. Candidate built in
this worktree with `cargo build --locked --release` (first attempt failed
with ENOSPC at 117 MiB free disk; retry succeeded in 2m06s after space was
freed externally).

## Revision pin — formal results describe only the measured revision

Every number in this audit was measured at `ce40c76` (above). That pin does
not transfer to later commits, including the integration base
`d7255f7803da8ff4879358257d65eb878f119469` or any commit after it. Quoting a
speed or memory ratio for a newer revision requires a fresh manifest from
`benchmarks/verify_release.py` (see below) recorded at that revision, on a
quiet machine. Do not edit the tables in this file to a new revision without
re-measuring; add a new dated section instead.

Coverage against the requested release evidence:

| Requested evidence | Harness / gate | Status at the pinned revision |
| --- | --- | --- |
| Startup (version, RPC start + `get_state`) | `benchmarks/cli.py` | Measured, noisy (below) |
| Peak memory | `benchmarks/cli.py --peak-rss`, `benchmarks/catalog.py` | cli.py measured; catalog not run |
| Large-session resume | `benchmarks/extended.py` (20,000 messages, RPC) | Measured, noisy (below) |
| End-to-end workload | `benchmarks/extended.py` loopback (read tool + reply) | One outside-sandbox smoke sample only |
| Artifact / attribution | `benchmarks/verify_release.py` (new gate) | Gate added after the pin; run at measurement time |
| GitHub verification | `.github/workflows/platform-matrix.yml` (`workflow_dispatch`) | Defined, first run still pending |

`benchmarks/verify_release.py` binds a measured candidate to its source:
it records full SHA-256, size, native format/architecture (Mach-O/ELF/PE
magic, no `file` dependency), live `--version` for both binaries (run with
the synthetic `fixture` credential only), Cargo name/version/license, the
attribution files listed below, benchmark-harness parse checks, and the
platform-workflow invariants. This port's binary embeds no git revision,
so the manifest's `--candidate-revision` is operator-supplied provenance:
with `--strict` the gate fails on a dirty tree or when HEAD differs from
that revision. Formal rerun, before any claim:

```sh
cargo build --locked --release
python3 benchmarks/verify_release.py /tmp/pi-v100-darwin-reference/pi/pi \
  target/release/pi-port --candidate-revision "$(git rev-parse HEAD)" \
  --strict --json /tmp/pi-release-manifest.json
python3 benchmarks/cli.py /tmp/pi-v100-darwin-reference/pi/pi target/release/pi-port --runs 11 --peak-rss
python3 benchmarks/extended.py /tmp/pi-v100-darwin-reference/pi/pi target/release/pi-port --runs 5 --peak-rss
```

In this hardening pass `benchmarks/extended.py` also stopped sharing state
between measured runs: each invocation now gets a fresh workspace, a fresh
copy of the 20,000-message fixture (opening a session may migrate it), and
loopback `models.json` in its own isolated agent directory; `--runs` and
`--peak-rss` platform are validated as in `cli.py`, and the resume workload
now also requires a successful `get_state` reply. No number above was
re-measured for these harness changes.

## Concurrent load — these numbers are NOT final

`uptime` load averages during measurement ranged from ~45 to ~170 on a
10-core machine (other worktrees building concurrently). Candidate wall
times are far above the quiet-machine medians recorded in HANDOFF.md
(e.g. version 38.09 ms here vs 8.27 ms at `076d0ee`). Treat every wall-time
figure below as a noisy lower bound on the speedup, not a release claim.
Peak-RSS figures are comparatively load-insensitive and are usable, but
must still be re-measured on the integrated revision (see rerun matrix).

## Commands run

```sh
cargo build --locked --release
python3 benchmarks/cli.py /tmp/pi-v100-darwin-reference/pi/pi target/release/pi-port --runs 11 --peak-rss
python3 benchmarks/extended.py /tmp/pi-v100-darwin-reference/pi/pi target/release/pi-port --runs 5 --peak-rss
```

`benchmarks/extended.py` is new in this change. It adds the two workloads
`benchmarks/cli.py` does not cover: (a) resume of a generated 20,000-message
Pi v3 session over RPC (`get_state` + `get_messages`, message count and last
text verified), and (b) a loopback OpenAI-compatible provider on 127.0.0.1
that requests a `read` tool call and then returns final text (both provider
calls and the final reply verified). Raw per-run samples are printed so
noisy runs stay visible. Workload (b) could not execute in this sandbox:
binding 127.0.0.1 raises `PermissionError: [Errno 1] Operation not
permitted`, and unsandboxed execution requires human approval, which is
disabled for this session. The harness is committed and must be run once
outside the sandbox (rerun matrix).

## Results (noisy — see load warning)

`benchmarks/cli.py`, median of 11, alternating order, isolated profiles:

| Workload | Reference | Candidate | Ratio |
| --- | ---: | ---: | ---: |
| `--version` wall | 498.92 ms | 38.09 ms | 13.1x |
| `--version` peak RSS | 121.33 MiB | 7.03 MiB | — |
| HTML export (1,000 msgs) wall | 357.40 ms | 50.52 ms | 7.1x |
| HTML export peak RSS | 128.95 MiB | 11.78 MiB | — |
| RPC start + `get_state` + exit wall | 337.22 ms | 14.14 ms | 23.8x |
| RPC peak RSS | 137.42 MiB | 13.67 MiB | — |

`benchmarks/extended.py`, median of 5 (raw samples recorded in the run log):

| Workload | Reference | Candidate | Ratio |
| --- | ---: | ---: | ---: |
| 20k-message resume + `get_messages` wall | 376.83 ms | 97.31 ms | 3.9x |
| Resume peak RSS | 177.38 MiB | 117.36 MiB | — |

Candidate resume raw ms: [97.42, 112.23, 97.31, 97.29, 96.67]; reference raw
ms: [376.83, 379.55, 436.69, 356.38, 345.52]. Resume candidate peak RSS is
only ~1.5x better than the reference (vs ~10-17x on the small workloads) —
the transcript dominates memory in both. Loopback agent workload: not run
(sandbox socket block above); no number claimed.

A coordinator smoke run outside the Muse sandbox exercised both workloads
against the same release binary. The loopback check additionally verified
successful execution of the `read` tool and its expected file contents.
That single recorded sample was 367.06 ms and 147.08 MiB for Pi, and
45.66 ms and 11.98 MiB for Rust, with other work still running. Use the
rerun matrix for release measurements.

Artifact metadata: reference `Mach-O 64-bit executable arm64`, 73 MiB,
adhoc linker-signed, links libicucore/libresolv/libc++/libSystem. Candidate
`Mach-O 64-bit executable arm64`, 25 MiB, adhoc linker-signed
(`Identifier=pi_port-…`), links Security/CoreFoundation/libiconv/libSystem.
SHA-256 candidate `24bbc42037491783…`, reference `64abe2cd05b1ebab…`
(full hashes in the run log). Windows reference (`/tmp/pi-v100-windows-reference/pi.exe`)
is `PE32+ executable (console) x86-64`. No Linux reference binary is cached
locally (source and logs only), and no candidate cross-build was produced
in this worktree — the platform matrix is owned by the platforms worktree.

## Packaging, attribution, and pins — findings

- Ownership/credit: project `LICENSE` is MIT, (c) 2026 dennisonbertram.
  `README.md` line 3 and `HANDOFF.md` line 3 credit Mario Zechner and the
  Pi contributors and link the Pi 1.0.0 tag; README line ~145 credits the
  MIT-licensed `@earendil-works/pi-ai` 1.0.0 catalog data. Upstream MIT
  notices are present at `tests/reference/LICENSE`,
  `assets/compaction/LICENSE`, `assets/themes/LICENSE`,
  `vendor/pi-ai/LICENSE`, `vendor/pi-tui/LICENSE`, `vendor/pi-coding-agent/LICENSE`, `src/edit/JSDIFF-LICENSE`
  (BSD 3-Clause, jsdiff), and `assets/export/vendor/{marked,highlight}.LICENSE`;
  each `vendor/*` crate carries its upstream license files.
- Gap: `Cargo.toml` has no `repository`/`homepage` field, so crates.io-style
  metadata cannot point readers at the GitHub repo or upstream. Add before
  any publish (does not affect the binary).
- Known observable difference: candidate `--version` prints `0.1.0` (Cargo
  package version, `src/main.rs:358`) where Pi prints `1.0.0`. This is the
  project's own versioning, but it is a visible CLI difference — confirm it
  is intended before release claims of exact observable parity.
- Test pins: differential fixtures under `tests/reference/` target Pi 1.0.0
  and carry the upstream MIT notice; the pinned upstream checkout reports
  exactly 1.0.0 (above). No version drift found.
- Build/verification commands in README (Verify section) and HANDOFF
  (Commands) agree: `cargo test --locked`, `cargo build --locked --release`,
  `benchmarks/cli.py`, plus catalog and live-OpenRouter commands. The full
  Cargo suite was not run in this worktree (ENOSPC history plus loopback
  fixtures blocked by the sandbox socket policy); prior green counts are
  recorded in HANDOFF.md and were not re-verified here.
- Published revision: local `origin/main` == HEAD == `ce40c76`. Live GitHub
  state was not contacted (no push/fetch performed, per constraints), so
  "published" is verified only against the local remote-tracking ref.
- `AGENTS.md` does not exist in this worktree or at `HEAD` (0 matches in
  `git ls-tree`); `HANDOFF.md` was used as the governing document instead.

## Rerun matrix — required on the integrated revision

All of the following must be rerun after the parallel worktrees integrate,
on a quiet machine (load ≪ core count), before any speed/memory claim:

0. `benchmarks/verify_release.py <reference> <candidate> --candidate-revision
   "$(git rev-parse HEAD)" --strict --json <scratch>/pi-release-manifest.json`
   first, so every number below is bound to the measured artifact hashes.
1. `benchmarks/cli.py --runs 11 --peak-rss` (all three workloads).
2. `benchmarks/extended.py --runs 5 --peak-rss`, including the loopback
   agent workload, which additionally needs a sandbox that permits
   binding 127.0.0.1 (or an unsandboxed shell).
3. `benchmarks/catalog.py` (not run here: it needs two pi-port release
   binaries; only one current-revision binary exists).
4. Full `cargo test --locked --no-fail-fast` and the live OpenRouter
   ignored tests, per HANDOFF Commands.
5. Cross-platform candidate builds (Linux arm64/x86-64, Windows) and a
   native-Windows run — owned by the platforms worktree, unverified here.
