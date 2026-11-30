# Historical repair results

Each accepted patch passed every selected upstream check in a fresh container. Clean passes also require the CLI to exit successfully before the deadline. Median finish counts from queue submission and includes unsuccessful sessions. Model active is the fraction of the batch during which at least one model request was in flight, counting overlapping intervals once. Other agents can execute tools during those intervals. A dash means tracing was unavailable.

## Hosted 6 GiB mixed queues

| Batch | Accepted | Clean passes | Wall s | Accepted/min | Peak MiB | Anon MiB | CPU s | OOM kills | Median finish s | Model active |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| hosted-roomy-a-w8-claude | 6/8 | 5 | 240.1 | 1.50 | 1285 | 1184 | 165.1 | 0 | 99.7 | 81% |
| hosted-roomy-a-w8-codex | 5/8 | 4 | 240.1 | 1.25 | 563 | 409 | 160.2 | 0 | 239.3 | 100% |
| hosted-roomy-a-w8-opencode | 6/8 | 5 | 240.0 | 1.50 | 2267 | 2010 | 149.4 | 0 | 130.5 | 98% |
| hosted-roomy-a-w8-pi | 7/8 | 6 | 240.1 | 1.75 | 932 | 743 | 198.3 | 0 | 72.8 | 51% |
| hosted-roomy-a-w8-typo | 8/8 | 6 | 240.1 | 2.00 | 1187 | 855 | 360.8 | 0 | 74.0 | 76% |
| hosted-roomy-b-w8-claude | 6/8 | 6 | 240.0 | 1.50 | 1201 | 1116 | 133.7 | 0 | 120.9 | 98% |
| hosted-roomy-b-w8-codex | 6/8 | 5 | 240.1 | 1.50 | 492 | 337 | 106.2 | 0 | 187.4 | 100% |
| hosted-roomy-b-w8-opencode | 7/8 | 7 | 240.0 | 1.75 | 2283 | 1988 | 144.7 | 0 | 79.8 | 95% |
| hosted-roomy-b-w8-pi | 7/8 | 6 | 240.1 | 1.75 | 769 | 618 | 191.4 | 0 | 97.2 | 91% |
| hosted-roomy-b-w8-typo | 8/8 | 8 | 227.9 | 2.11 | 756 | 385 | 317.0 | 0 | 69.2 | 53% |

## Hosted 1,536 MiB queues, including OOM probes

| Batch | Accepted | Clean passes | Wall s | Accepted/min | Peak MiB | Anon MiB | CPU s | OOM kills | Median finish s | Model active |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| hosted-pressure-w4-opencode | 8/8 | 5 | 444.0 | 1.08 | 1536 | 1182 | 411.4 | 0 | 254.5 | 68% |
| hosted-pressure-w8-claude | 7/8 | 7 | 240.0 | 1.75 | 1403 | 1282 | 247.4 | 0 | 146.9 | 90% |
| hosted-pressure-w8-codex | 5/8 | 2 | 240.1 | 1.25 | 420 | 244 | 174.1 | 0 | 240.0 | 100% |
| hosted-pressure-w8-opencode | 6/8 | 6 | 195.7 | 1.84 | 1536 | 1513 | 151.9 | 2 | 111.8 | 97% |
| hosted-pressure-w8-pi | 8/8 | 7 | 240.1 | 2.00 | 845 | 535 | 273.7 | 0 | 80.5 | 79% |
| hosted-pressure-w8-typo | 8/8 | 7 | 240.1 | 2.00 | 672 | 479 | 156.2 | 0 | 104.3 | 72% |

## Hosted recent Click repairs

| Batch | Accepted | Clean passes | Wall s | Accepted/min | Peak MiB | Anon MiB | CPU s | OOM kills | Median finish s | Model active |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| hosted-recent-w3-claude | 2/3 | 0 | 240.1 | 0.50 | 1103 | 1064 | 476.8 | 0 | 240.0 | 61% |
| hosted-recent-w3-codex | 3/3 | 0 | 240.1 | 0.75 | 451 | 410 | 204.3 | 0 | 240.0 | 100% |
| hosted-recent-w3-opencode | 2/3 | 0 | 240.1 | 0.50 | 1372 | 1259 | 540.2 | 0 | 240.0 | 52% |
| hosted-recent-w3-pi | 1/3 | 0 | 240.1 | 0.25 | 830 | 791 | 534.3 | 0 | 240.0 | 46% |
| hosted-recent-w3-typo | 2/3 | 0 | 240.0 | 0.50 | 698 | 636 | 523.2 | 0 | 240.0 | 42% |

## Interrupted hosted runs

| Batch | Accepted | Clean passes | Wall s | Accepted/min | Peak MiB | Anon MiB | CPU s | OOM kills | Median finish s | Model active |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| interrupted-pressure-w8-codex | 7/8 | 4 | 240.1 | 1.75 | 582 | 346 | 122.7 | 0 | 223.6 | — |

## Four-job pytest queues and calibration

| Batch | Accepted | Clean passes | Wall s | Accepted/min | Peak MiB | Anon MiB | CPU s | OOM kills | Median finish s | Model active |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| high1-claude | 0/4 | 0 | 1.0 | 0.00 | 541 | 494 | 3.2 | 0 | 0.9 | — |
| high1-codex | 4/4 | 3 | 240.1 | 1.00 | 429 | 336 | 54.0 | 0 | 190.0 | — |
| high1-opencode | 4/4 | 3 | 240.0 | 1.00 | 1530 | 1047 | 202.6 | 0 | 83.6 | — |
| high1-pi | 4/4 | 4 | 139.9 | 1.71 | 512 | 332 | 58.7 | 0 | 92.3 | — |
| high1-typo | 2/4 | 1 | 46.2 | 2.60 | 221 | 79 | 12.4 | 0 | 34.1 | — |
| high1fixed-claude | 4/4 | 3 | 240.1 | 1.00 | 893 | 819 | 211.6 | 0 | 141.2 | 68% |
| high1fixed-codex | 4/4 | 1 | 240.0 | 1.00 | 1090 | 837 | 210.8 | 0 | 240.0 | 100% |
| high1fixed-pi | 4/4 | 4 | 124.2 | 1.93 | 715 | 299 | 47.9 | 0 | 40.0 | 82% |
| high1fixed-typo | 4/4 | 4 | 127.6 | 1.88 | 614 | 102 | 43.3 | 0 | 71.9 | 92% |
| high2-claude | 4/4 | 3 | 240.1 | 1.00 | 1001 | 909 | 125.2 | 0 | 124.8 | 88% |
| high2-codex | 3/4 | 2 | 240.1 | 0.75 | 823 | 340 | 141.9 | 0 | 228.6 | 100% |
| high2-opencode | 4/4 | 3 | 240.1 | 1.00 | 1471 | 1144 | 244.9 | 0 | 151.8 | 80% |
| high2-pi | 4/4 | 4 | 123.4 | 1.94 | 818 | 339 | 57.1 | 0 | 50.5 | 79% |
| high2-typo | 3/4 | 1 | 66.0 | 2.73 | 116 | 49 | 7.6 | 0 | 35.4 | 76% |
| high2fixed-typo | 4/4 | 4 | 172.5 | 1.39 | 250 | 119 | 82.0 | 0 | 58.5 | 77% |

