"""Render batch scores from independently replayed patches."""

import argparse
import json
from pathlib import Path
from statistics import median


def summarize(batch):
    data = json.loads((batch / "metrics.json").read_text())
    jobs = data["jobs"]
    accepted = sum(job["accepted"] for job in jobs)
    clean = sum(job["accepted"] and job["exit"] == 0 for job in jobs)
    seconds = data["wall_s"]
    timing = batch / "model-timing.json"
    active = "—"
    if timing.exists() and "started_at" in data:
        start = data["started_at"]
        end = start + seconds
        intervals = sorted(
            (max(start, e["start"]), min(end, e["end"]))
            for e in json.loads(timing.read_text())
            if e["end"] > start and e["start"] < end
        )
        cutoff = start
        duration = 0.0
        for left, right in intervals:
            duration += max(0.0, right - max(left, cutoff))
            cutoff = max(cutoff, right)
        active = f"{duration / seconds:.0%}"
    return [
        batch.name,
        f"{accepted}/{len(jobs)}",
        str(clean),
        f"{seconds:.1f}",
        f"{accepted * 60 / seconds:.2f}",
        f"{data['peak_bytes'] / 2**20:.0f}",
        f"{data['peak_anon_bytes'] / 2**20:.0f}",
        f"{data['cpu_s']:.1f}",
        str(data["oom_kills"]),
        f"{median(j['finish_s'] for j in jobs):.1f}",
        active,
    ]


def table(batches):
    print(
        "| Batch | Accepted | Clean passes | Wall s | Accepted/min | Peak MiB | Anon MiB | CPU s | OOM kills | Median finish s | Model active |"
    )
    print("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|")
    for b in batches:
        print("| " + " | ".join(summarize(b)) + " |")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("results", type=Path)
    a = p.parse_args()
    batches = [x.parent for x in sorted(a.results.glob("*/metrics.json"))]
    print("# Historical repair results\n")
    print(
        "Each accepted patch passed every selected upstream check in a fresh container. Clean passes also require the CLI to exit successfully before the deadline. Median finish counts from queue submission and includes unsuccessful sessions. Model active is the fraction of the batch during which at least one model request was in flight, counting overlapping intervals once. Other agents can execute tools during those intervals. A dash means tracing was unavailable.\n"
    )
    for heading, prefix in [
        ("Hosted 6 GiB mixed queues", "hosted-roomy-"),
        ("Hosted 1,536 MiB queues, including OOM probes", "hosted-pressure-"),
        ("Hosted recent Click repairs", "hosted-recent-"),
        ("Interrupted hosted runs", "interrupted-"),
        ("Recent Click issues", "recent-"),
        ("Four-job pytest queues and calibration", "high"),
    ]:
        selected = [b for b in batches if b.name.startswith(prefix)]
        if selected:
            print("## " + heading + "\n")
            table(selected)
            print()


if __name__ == "__main__":
    main()
