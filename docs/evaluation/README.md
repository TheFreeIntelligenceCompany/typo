# Harness evaluation

The worker-density pilot measures fresh CLI sessions sharing a CPU and memory budget. The historical repair experiment measures the same resource tradeoff on full repositories with independent upstream tests. Inference runs remotely in both experiments.

## Historical pytest repairs

Four real pytest defects cover source ranges in rewritten assertion bytecode, parameterized fixture caching, importlib-mode namespace packages and boolean approximate comparisons. Each worker starts with the complete immediate parent of the upstream fix, without Git history. A network-isolated container can reach only the model gateway. Each session has a private home and repository. The grader applies the submitted source diff to a fresh baseline, overlays the upstream test file and checks the selected regressions and adjacent behavior. The unchanged baseline must fail and the upstream fix must pass for each case.

The measured worker has four vCPUs. Primary runs start all four repairs simultaneously on a 6 GiB worker, twice in opposite harness and task order. A constrained run uses the same jobs with a smaller memory cap. Source patches left at the deadline are graded, including those from timed-out sessions. Wall time covers cold agent startup, reasoning, model calls, tool execution and queueing. Setup and independent grading are outside that interval. Memory is the sampled cgroup total across the harnesses, tools and file cache. CPU is cgroup CPU time. The separate anonymous-memory peak helps distinguish resident work from reclaimable file cache. The benchmark measures a single-host worker with remote inference. GitHub Actions independently checks the grades.

The five CLIs keep their own tool sets, prompts and wire protocols. The gateway requests DeepSeek V4.1 Flash 1017 through OpenRouter with routing pinned to Baseten. Public historical fixes may be present in model training data. Four tasks from one codebase cannot establish a general agent ranking.

## Earlier worker-density and FrontierHarness pilot

The [worker report](pilot/report.txt), [batch measurements](pilot/measurements.csv) and [FrontierHarness round totals](pilot/frontier-rounds.csv) document the earlier workload. With ten SQL agents on a 6 GiB worker, Typo and OpenCode both passed 20/20 across two batches. Typo peaked at 165–172 MiB and OpenCode at 4,715–4,796 MiB. Throughput was 28.57 and 26.65 correct jobs/min respectively. Most of the extra memory headroom was unused in this particular ten-job queue. The 768 MiB results show what happened when memory constrained concurrency.

## Mixed queue and memory pressure

The mixed queue adds four Jinja defects in native macro values, required-block parsing, async expression code generation, and pickling an environment. Together with the pytest cases, each eight-job queue contains eight distinct historical repairs. Jinja grading runs the whole affected upstream test module. All eight parent snapshots failed their checks and all eight upstream repairs passed on Linux ARM64 before the mixed experiment started.

Start all eight jobs simultaneously at 6 GiB and at 1,536 MiB. If the kernel kills a process under either budget, repeat the whole queue with half the concurrency until there are no OOM kills or the width reaches one. Publish every attempt, including unusable widths, calibration failures and timeouts. Compare accepted jobs per wall-clock minute at the first observed OOM-free width, subject to the pass count. This policy measures cold process fan-out. Warm servers, pooled sessions, different models and different deadlines can change the result.

The per-session limit is 240 seconds. Ubuntu-hosted Actions grades in fresh unprivileged, network-disabled containers. The live local worker is Linux ARM64 inside a VM on Apple silicon. Raw cgroup peaks include clean repository pages, child test processes and harness memory; all four CPUs share the same memory limit. Comparison of the *same* queue with the same cap is the main endpoint. A RAM ratio alone does not establish an equal throughput or cost ratio.

## Recent issue holdout

The third repository is Click. Its three held-out changes were merged November 5, 6 and 12, 2026. They cover echoed control bytes during binary and line-oriented input, invocation-local context settings, and display-width-aware wrapping of command help. Each predates this experiment and postdates the October 17 identifier of the pinned model. The provider's training cutoff is unknown. The three jobs start together at 6 GiB once per harness. Neither prompts nor the Typo build are tuned on these outcomes. The original code failed 7, 13, and 10 upstream checks respectively; all three reference fixes passed their complete selection.
