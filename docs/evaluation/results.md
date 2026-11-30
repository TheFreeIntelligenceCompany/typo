# Historical repair results

Each accepted patch passed every selected upstream check in a fresh container. Clean passes also require the CLI to exit successfully before the deadline. Median finish counts from queue submission and includes unsuccessful sessions. Model active is the fraction of the batch during which at least one model request was in flight, counting overlapping intervals once. Other agents can execute tools during those intervals. A dash means tracing was unavailable.

## Four-job pytest queues and calibration

| Batch | Accepted | Clean passes | Wall s | Accepted/min | Peak MiB | Anon MiB | CPU s | OOM kills | Median finish s | Model active |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| high1-claude | 0/4 | 0 | 1.0 | 0.00 | 541 | 494 | 3.2 | 0 | 0.9 | — |
| high1-codex | 4/4 | 3 | 240.1 | 1.00 | 429 | 336 | 54.0 | 0 | 190.0 | — |
| high1-opencode | 4/4 | 3 | 240.0 | 1.00 | 1530 | 1047 | 202.6 | 0 | 83.6 | — |
| high1-pi | 4/4 | 4 | 139.9 | 1.71 | 512 | 332 | 58.7 | 0 | 92.3 | — |
| high1-typo | 2/4 | 1 | 46.2 | 2.60 | 221 | 79 | 12.4 | 0 | 34.1 | — |
| high2-claude | 4/4 | 3 | 240.1 | 1.00 | 1001 | 909 | 125.2 | 0 | 124.8 | 88% |
| high2-opencode | 4/4 | 3 | 240.1 | 1.00 | 1471 | 1144 | 244.9 | 0 | 151.8 | 80% |
| high2-typo | 3/4 | 1 | 66.0 | 2.73 | 116 | 49 | 7.6 | 0 | 35.4 | 76% |

