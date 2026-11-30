"""Plot the measured hosted queues. Requires matplotlib."""

import argparse
from collections import defaultdict
import json
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt

NAMES = {
    "typo": "Typo",
    "pi": "Pi",
    "codex": "Codex",
    "claude": "Claude Code",
    "opencode": "OpenCode",
}
COLORS = {
    "typo": "#13685c",
    "pi": "#2563a9",
    "codex": "#684795",
    "claude": "#a5491d",
    "opencode": "#455364",
}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("results", type=Path)
    p.add_argument("output", type=Path)
    a = p.parse_args()
    groups = defaultdict(list)
    for path in sorted(a.results.glob("hosted-*/metrics.json")):
        row = json.loads(path.read_text())
        if "recent" in path.parent.name or row["oom_kills"]:
            continue
        condition = "pressure" if "pressure" in path.parent.name else "roomy"
        groups[(condition, row["arm"])].append(row)
    fig, axes = plt.subplots(2, 2, figsize=(12, 7.8), sharey=True)
    fig.subplots_adjust(
        left=0.12, right=0.92, top=0.85, bottom=0.15, hspace=0.48, wspace=0.28
    )
    for line, (condition, cap) in enumerate(
        [("roomy", "6 GiB"), ("pressure", "1.5 GiB")]
    ):
        for col, metric in enumerate(["memory", "throughput"]):
            ax = axes[line, col]
            ax.set_title(
                f"{cap} worker   ·   "
                + ("Peak local memory" if col == 0 else "Verified repairs per minute"),
                loc="left",
                fontsize=12,
                weight="bold",
            )
            for y, arm in enumerate(NAMES):
                rows = groups.get((condition, arm), [])
                if not rows:
                    continue
                if metric == "memory":
                    values = [r["peak_bytes"] / 2**20 for r in rows]
                    value = max(values)
                    note = f"{value:,.0f}"
                else:
                    values = [
                        sum(j["accepted"] for j in r["jobs"]) * 60 / r["wall_s"]
                        for r in rows
                    ]
                    passed = sum(sum(j["accepted"] for j in r["jobs"]) for r in rows)
                    total = sum(len(r["jobs"]) for r in rows)
                    value = passed * 60 / sum(r["wall_s"] for r in rows)
                    note = f"{value:.2f}  ({passed}/{total})"
                ax.barh(y, value, height=0.53, color=COLORS[arm], alpha=0.87)
                ax.annotate(
                    note,
                    (value, y),
                    xytext=(5, 0),
                    textcoords="offset points",
                    va="center",
                    fontsize=9,
                )
                if len(values) > 1:
                    ax.scatter(
                        values,
                        [y] * len(values),
                        color="#192127",
                        marker="|",
                        s=66,
                        linewidth=1,
                    )
            ax.set_yticks(range(len(NAMES)), list(NAMES.values()))
            ax.set_ylim(len(NAMES) - 0.5, -0.5)
            ax.margins(x=0.28 if col == 0 else 0.47)
            ax.set_xlabel("MiB" if col == 0 else "Accepted source patches / minute")
            ax.grid(axis="x", alpha=0.15)
            ax.set_axisbelow(True)
            for edge in ["top", "right", "left"]:
                ax.spines[edge].set_visible(False)
    fig.suptitle(
        "Eight independent repository repairs on one CI worker",
        x=0.12,
        ha="left",
        fontsize=19,
        weight="bold",
    )
    fig.text(
        0.12,
        0.09,
        "Four vCPUs per worker. Same hosted DeepSeek model. Numbers in parentheses show accepted patches / assignments.",
        fontsize=9,
    )
    fig.text(
        0.12,
        0.06,
        "6 GiB: two reversed-order blocks; ticks mark each run. 1.5 GiB: first tested width with zero kernel OOM kills.",
        fontsize=9,
    )
    fig.savefig(a.output, dpi=160, bbox_inches="tight", facecolor="white")
    plt.close(fig)


if __name__ == "__main__":
    main()
