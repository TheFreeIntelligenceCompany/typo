# Measurements

Measured on 2026-12-31, after the merge of wave 2. Sizes are those of the review fixes after it. The Rust version is
`cargo build --release --locked` (rustc 1.100.1) of the same tree, version 0.1.56.

Machine: virtual machine, 4 processors of an Intel Xeon at 2.30 GHz, 16 GB memory,
Linux 6.18.44, NASM 2.16.01.

| Measure | Assembly | Rust | Budget | |
|---|---|---|---|---|
| Stripped executable, embedded data excluded | 755 508 bytes | not separable | 262 144 bytes | **missed** by 493 364 bytes |
| Stripped executable, whole file | 1 914 488 bytes | 53 205 904 bytes | | |
| `--version` | 0.221 ms | 1.603 ms | under 1 ms | met |
| `--help` | 0.246 ms | 1.761 ms | | |
| RPC start, `get_state`, exit | 0.483 ms | 3.152 ms | under 2 ms | met |
| Resident memory of an idle RPC process | 864 KiB | 19 664 KiB | under 1 MiB | met |
| `-p`, one whole turn with a local model | 618 ms | 613 ms | | |
| Largest process of that turn, resident | 11 028 KiB | 22 024 KiB | | |

The comparison is not like for like: this build has the features that `PARITY.md` calls
`done`, the Rust version has all of them. The size grows with every wave: wave 1
ended at 425 932 bytes and 624 KiB of idle memory. The size budget will be missed by more, and
the memory budget is close, unless the code and the static buffers are made denser.

## How

- Size: `make size` (`scripts/size.py`). Embedded data is the section `.embed`: help,
  model catalog, tool descriptions.
- Times: `make bench` (`scripts/bench.py`), medians of 300 runs each, both programs taking
  turns, wall clock around Python's `subprocess.run`, empty HOME, only `HOME` and `PATH` set.
  `/bin/true`, which is dynamically linked, took 0.879 ms the same way.
- Memory: `VmRSS` of one process, 0.5 s after it answered `get_state`. HOME was empty.
  A configured provider adds the parsed models of that provider.
- The turn: `typo -p -ns --no-session "Say hello."`, also `make bench`, with
  `TYPO_LLAMA_SERVER` and `TYPO_MODEL` set as for the tests (DESIGN.md): medians of 40 runs
  each after one that was not counted, taking turns, against `llama-server` (llama.cpp) on
  127.0.0.1 with Qwen3 0.6B. Nearly all of the time is the model writing ten tokens, the same
  for both, so this row says little about the programs. Memory is the highest `VmHWM` in 5
  more runs of any process of the tree, which is `typo` or the `curl` it starts.
