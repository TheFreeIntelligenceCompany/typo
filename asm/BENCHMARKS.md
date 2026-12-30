# Measurements

Measured on 2026-12-30, after the fixes to wave 1 and the move to a published model. The Rust version is
`cargo build --release --locked` (rustc 1.100.1) of the same tree, version 0.1.56.

Machine: virtual machine, 4 processors of an Intel Xeon at 2.30 GHz, 16 GB memory,
Linux 6.18.44, NASM 2.16.01.

| Measure | Assembly | Rust | Budget | |
|---|---|---|---|---|
| Stripped executable, embedded data excluded | 425 932 bytes | not separable | 262 144 bytes | **missed** by 163 788 bytes |
| Stripped executable, whole file | 1 564 224 bytes | 53 205 904 bytes | | |
| `--version` | 0.312 ms | 1.893 ms | under 1 ms | met |
| `--help` | 0.322 ms | 2.019 ms | | |
| RPC start, `get_state`, exit | 0.554 ms | 3.677 ms | under 2 ms | met |
| Resident memory of an idle RPC process | 624 KiB | 19 324 KiB | under 1 MiB | met |
| `-p`, one whole turn with a local model | 677 ms | 692 ms | | |
| Largest process of that turn, resident | 11 056 KiB | 21 316 KiB | | |

The comparison is not like for like: this build has the features that `PARITY.md` calls
`done`, the Rust version has all of them. The size grows with every wave, so the
size budget will be missed by more unless the code is made denser.

## How

- Size: `make size` (`scripts/size.py`). Embedded data is the section `.embed`: help,
  model catalog, tool descriptions.
- Times: `make bench` (`scripts/bench.py`), medians of 300 runs each, both programs taking
  turns, wall clock around Python's `subprocess.run`, empty HOME, only `HOME` and `PATH` set.
  `/bin/true`, which is dynamically linked, took 1.009 ms the same way.
- Memory: `VmRSS` of one process, 0.5 s after it answered `get_state`. HOME was empty.
  A configured provider adds the parsed models of that provider.
- The turn: `typo -p -ns --no-session "Say hello."`, also `make bench`, with
  `TYPO_LLAMA_SERVER` and `TYPO_MODEL` set as for the tests (DESIGN.md): medians of 40 runs
  each after one that was not counted, taking turns, against `llama-server` (llama.cpp) on
  127.0.0.1 with Qwen3 0.6B. Nearly all of the time is the model writing ten tokens, the same
  for both, so this row says little about the programs. Memory is the highest `VmHWM` in 5
  more runs of any process of the tree, which is `typo` or the `curl` it starts.
