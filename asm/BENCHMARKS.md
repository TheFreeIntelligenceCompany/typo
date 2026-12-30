# Measurements

Measured on 2026-12-30, after the fixes to wave 1. The Rust version is
`cargo build --release --locked` (rustc 1.100.1) of the same tree, version 0.1.56.

Machine: virtual machine, 4 processors of an Intel Xeon at 2.30 GHz, 16 GB memory,
Linux 6.18.44, NASM 2.16.01.

| Measure | Assembly | Rust | Budget | |
|---|---|---|---|---|
| Stripped executable, embedded data excluded | 425 916 bytes | not separable | 262 144 bytes | **missed** by 163 772 bytes |
| Stripped executable, whole file | 1 564 208 bytes | 53 205 904 bytes | | |
| `--version` | 0.335 ms | 2.023 ms | under 1 ms | met |
| `--help` | 0.356 ms | 2.314 ms | | |
| RPC start, `get_state`, exit | 0.675 ms | 4.667 ms | under 2 ms | met |
| Resident memory of an idle RPC process | 628 KiB | 18 892 KiB | under 1 MiB | met |
| `-p hello`, one whole turn with a local model | 13.0 ms | 19.4 ms | | |
| Largest process of that turn, resident | 14 760 KiB | 21 772 KiB | | |

The comparison is not like for like: this build has the features that `PARITY.md` calls
`done`, the Rust version has all of them. The size grows with every wave, so the
size budget will be missed by more unless the code is made denser.

## How

- Size: `make size` (`scripts/size.py`). Embedded data is the section `.embed`: help,
  model catalog, tool descriptions.
- Times: `make bench` (`scripts/bench.py`), medians of 300 runs each, both programs taking
  turns, wall clock around Python's `subprocess.run`, empty HOME, only `HOME` and `PATH` set.
  `/bin/true`, which is dynamically linked, took 1.110 ms the same way.
- Memory: `VmRSS` of one process, 0.5 s after it answered `get_state`. HOME was empty.
  A configured provider adds the parsed models of that provider.
- The turn (the model is the trained one that DESIGN.md wants replaced): `typo -p -ns --no-session hello`, medians of 40 runs each after one that was not
  counted, taking turns, against `llama-server` (llama.cpp) on 127.0.0.1 with the model
  of `tests/model_train.py`; commit 8001e08f. The time includes the server's. Memory is
  `ru_maxrss` from `wait4`, the largest process of the tree, which here is `curl` or `typo`.
