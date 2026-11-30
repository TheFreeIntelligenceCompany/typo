# Process memory during the eight-repair queue

The 6 GiB hosted chart compares whole workers. Typo exceeded Pi in the first hosted run (1,187 vs 932 MiB) and was nearly tied in the repeat (756 vs 769 MiB). Those runs recorded cgroup statistics without process-level samples. To measure the executables themselves, we reran the same eight historical repairs locally under Linux ARM64 with four vCPUs and a 6 GiB cap. Each fresh CLI could choose its own tool calls. The observer sampled proportional set size (PSS), which apportions shared resident pages among the processes mapping them.

| One local batch per harness | Typo | Stock Pi 1.7.0 |
|---|---:|---:|
| Highest simultaneous sum of CLI PSS | 31.8 MiB | 555.1 MiB |
| Highest sampled whole-worker memory | 494.5 MiB | 1,102.1 MiB |
| Independently accepted repairs | 7/8 | 8/8 |
| Batch wall time | 231.5 s | 240.1 s |

**The CLI processes used about 17× less resident memory in aggregate with Typo in this run.** The whole worker used about 55% less peak memory. Pi produced one additional accepted patch. These figures measure one live pair with different tool trajectories. They cannot reconstruct an earlier CI peak.

## Inside the peak

The slower PSS sampler saw a 493.5 MiB Typo worker peak and a 1,079.3 MiB Pi worker peak. The table uses each worker's own peak PSS-sampling instant. At that instant, several early jobs had already exited.

| Measurement at that instant | Typo at 196.0 s | Pi at 68.7 s |
|---|---:|---:|
| CLI processes, PSS | 13.9 MiB | 404.9 MiB |
| Python child processes, PSS | 186.4 MiB | 128.2 MiB |
| Cgroup anonymous memory | 186.7 MiB | 505.4 MiB |
| Cgroup file memory | 187.8 MiB | 474.4 MiB |
| Cgroup kernel memory | 118.8 MiB | 99.4 MiB |

The process rows and cgroup rows describe overlapping accounting views. In particular, mapped file pages contribute to PSS. The peak CLI sum can occur well before the worker peak. Test subprocesses, cached repository and tool files, and kernel memory all count against the worker's memory limit. That explains how a low-overhead agent can run in a worker with a much higher peak.

[Typo samples and candidate patches](ci-repairs/profile-fixed-typo/) · [Pi samples and candidate patches](ci-repairs/profile-fixed-pi/) · [Profiling instructions](../../benchmarks/ci_repairs/README.md#attribute-worker-memory)
