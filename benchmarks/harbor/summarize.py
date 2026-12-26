"""Compare the harnesses of a Harbor job: python3 summarize.py jobs/<name> [more jobs]"""

import json
import sys
from collections import Counter, defaultdict
from datetime import datetime
from math import comb
from pathlib import Path
from statistics import median

# The container, the grader or the model service failed, so the trial says nothing about the harness.
NOT_THE_HARNESS = ("Setup", "Environment", "Sandbox", "Verifier", "RewardFile", "Healthcheck", "Api", "Authentication",
                   "NetworkConnection", "ModelNotFound")


def seconds(span):
    start, end = (datetime.fromisoformat(span[k].replace("Z", "+00:00")) for k in ("started_at", "finished_at"))
    return (end - start).total_seconds()


def sign_test(wins, losses):
    """How often a difference at least this large appears when two harnesses are equally good."""
    n = wins + losses
    return min(1.0, 2 * sum(comb(n, k) for k in range(max(wins, losses), n + 1)) / 2**n) if n else 1.0


def load(jobs):
    scores, spans, tokens = defaultdict(lambda: defaultdict(list)), defaultdict(list), defaultdict(list)
    versions, left_out, errors = defaultdict(set), Counter(), defaultdict(Counter)
    for path in (p for job in jobs for p in Path(job).glob("*/result.json")):
        trial = json.loads(path.read_text())
        agent = trial["agent_info"]["name"]
        versions[agent].add(trial["agent_info"]["version"])
        error = (trial.get("exception_info") or {}).get("exception_type")
        if error:
            errors[agent][error] += 1
        reward = ((trial.get("verifier_result") or {}).get("rewards") or {}).get("reward")
        if error and not reward:
            # Otherwise it crashed or ran out of time, which counts as a failure.
            reward = None if any(word in error for word in NOT_THE_HARNESS) else 0
        if reward is None:
            left_out[agent] += 1
            continue
        scores[agent][trial["task_name"]].append(float(reward))
        if trial.get("agent_execution"):
            spans[agent].append(seconds(trial["agent_execution"]))
        used = trial.get("agent_result") or {}
        if used.get("n_input_tokens"):
            tokens[agent].append((used["n_input_tokens"], used["n_output_tokens"] or 0))
    return scores, spans, tokens, versions, left_out, errors


def main(jobs):
    scores, spans, tokens, versions, left_out, errors = load(jobs)
    mean = lambda values: sum(values) / len(values)
    # Only tasks that every harness was graded on, so that none gets an easier set.
    shared = set.intersection(*(set(tasks) for tasks in scores.values()))
    rate = {a: mean([mean(scores[a][t]) for t in shared]) if shared else 0 for a in scores}
    print(f"{len(shared)} tasks graded for every harness\n")
    print("| Harness | Version | Solved | Median time | Median input tokens | Median output tokens | Left out | Errors |")
    print("|---|---|---:|---:|---:|---:|---:|---|")
    for a in sorted(scores, key=lambda a: -rate[a]):
        used = tokens[a] or [(0, 0)]
        print(f"| {a} | {', '.join(sorted(versions[a]))} | {rate[a]:.0%} | {median(spans[a] or [0]):.0f} s "
              f"| {median(i for i, _ in used):,.0f} | {median(o for _, o in used):,.0f} | {left_out[a]} "
              f"| {', '.join(f'{k} {n}' for k, n in errors[a].items()) or '-'} |")
    if "typo" in scores:
        print("\n| Typo against | Better on | Worse on | Same | Chance of this gap if equal |\n|---|---:|---:|---:|---:|")
        for a in sorted(set(scores) - {"typo"}):
            gaps = [mean(scores["typo"][t]) - mean(scores[a][t]) for t in shared]
            wins, losses = sum(g > 0 for g in gaps), sum(g < 0 for g in gaps)
            print(f"| {a} | {wins} | {losses} | {len(gaps) - wins - losses} | {sign_test(wins, losses):.0%} |")
        print("\nTasks Typo failed and another harness solved:")
        for t in sorted(shared):
            others = [a for a in sorted(scores) if a != "typo" and mean(scores[a][t]) > mean(scores["typo"][t])]
            if others:
                print(f"- {t}: {', '.join(others)}")


if __name__ == "__main__":
    assert (sign_test(5, 0), sign_test(3, 3), sign_test(0, 0)) == (0.0625, 1.0, 1.0)
    main(sys.argv[1:] or sys.exit(__doc__))
