"""Compare the harnesses of a Harbor job: python3 summarize.py jobs/<name> [more jobs]"""

import json
import sys
from collections import Counter, defaultdict
from datetime import datetime
from math import comb
from pathlib import Path
from statistics import median

# Errors that are the harness's own result. After any other one (container, installation, grader, model
# service, a cancelled job) the trial says nothing about the harness.
THE_HARNESS = {"NonZeroAgentExitCodeError", "AgentTimeoutError", "ContextWindowExceededError",
               "OutputTokenExceededError", "AgentSafetyRefusalError"}
# Harnesses end differently when the OpenRouter key has no money left, some without any error.
NO_MONEY = (b"Key limit exceeded", b"requires more credits", b"Insufficient credits")


def seconds(span):
    start, end = (datetime.fromisoformat(span[k].replace("Z", "+00:00")) for k in ("started_at", "finished_at"))
    return (end - start).total_seconds()


def sign_test(wins, losses):
    """How often a difference at least this large appears when two harnesses are equally good."""
    n = wins + losses
    return min(1.0, 2 * sum(comb(n, k) for k in range(max(wins, losses), n + 1)) / 2**n) if n else 1.0


def load(jobs):
    trials, versions, models = defaultdict(lambda: defaultdict(list)), defaultdict(set), set()
    seen = set()
    left_out, errors = Counter(), defaultdict(Counter)
    for path in sorted(p for job in jobs for p in Path(job).glob("*/result.json")):
        trial = json.loads(path.read_text())
        info = trial["agent_info"]
        agent = info["name"]
        models.add((info.get("model_info") or {}).get("name"))
        seen.add(agent)
        error = (trial.get("exception_info") or {}).get("exception_type")
        reward = ((trial.get("verifier_result") or {}).get("rewards") or {}).get("reward")
        if not reward and any(word in log.read_bytes() for log in (path.parent / "agent").rglob("*")
                              if log.is_file() for word in NO_MONEY):
            error, reward = "OutOfMoney", None
        elif not trial.get("agent_execution"):
            error, reward = error or "NeverStarted", None
        elif error and not reward:
            reward = 0 if error in THE_HARNESS else None
        if error:
            errors[agent][error] += 1
        if reward is None:
            left_out[agent] += 1
            continue
        versions[agent].add(info["version"])
        used = trial.get("agent_result") or {}
        span = trial.get("agent_execution")
        trials[agent][trial["task_name"]].append(
            (float(reward), span and seconds(span), used.get("n_input_tokens"), used.get("n_output_tokens")))
    if len(models) != 1:
        sys.exit(f"These trials did not all use one model: {sorted(map(str, models))}")
    for agent in seen:
        versions[agent]  # Also one that was never graded stays in the table.
    if changed := [a for a in seen if len(versions[a]) > 1]:
        sys.exit(f"More than one version of: {', '.join(changed)}")
    return trials, versions, models.pop(), left_out, errors


def main(jobs):
    trials, versions, model, left_out, errors = load(jobs)
    mean = lambda values: sum(values) / len(values)
    # Only tasks that every harness was graded on, and equally often, so that none gets an easier set.
    shared = set.intersection(*(set(trials[a]) for a in versions))
    kept = {a: {t: trials[a][t][:min(len(trials[b][t]) for b in versions)] for t in shared} for a in versions}
    scores = {a: {t: [trial[0] for trial in kept[a][t]] for t in shared} for a in versions}
    rate = {a: mean([mean(scores[a][t]) for t in shared]) if shared else 0 for a in versions}

    def middle(agent, column, unit=""):
        values = [trial[column] for task in kept[agent].values() for trial in task if trial[column] is not None]
        return f"{median(values):,.0f}{unit}" if values else "?"

    print(f"{model}, {len(shared)} tasks graded for every harness\n")
    print("| Harness | Version | Solved | Median time | Median input tokens | Median output tokens | Left out | Errors |")
    print("|---|---|---:|---:|---:|---:|---:|---|")
    for a in sorted(versions, key=lambda a: -rate[a]):
        print(f"| {a} | {', '.join(versions[a]) or '?'} | {f'{rate[a]:.0%}' if shared else '?'} | {middle(a, 1, ' s')} "
              f"| {middle(a, 2)} | {middle(a, 3)} | {left_out[a]} "
              f"| {', '.join(f'{k} {n}' for k, n in errors[a].items()) or '-'} |")
    if "typo" in versions and shared:
        print("\n| Typo against | Better on | Worse on | Same | Chance of this gap if equal |\n|---|---:|---:|---:|---:|")
        for a in sorted(set(scores) - {"typo"}):
            gaps = [mean(scores["typo"][t]) - mean(scores[a][t]) for t in shared]
            wins, losses = sum(g > 0 for g in gaps), sum(g < 0 for g in gaps)
            print(f"| {a} | {wins} | {losses} | {len(gaps) - wins - losses} | {sign_test(wins, losses):.0%} |")
        print("\nTasks another harness did better than Typo:")
        for t in sorted(shared):
            others = [a for a in sorted(scores) if a != "typo" and mean(scores[a][t]) > mean(scores["typo"][t])]
            if others:
                print(f"- {t}: {', '.join(others)}")


if __name__ == "__main__":
    assert (sign_test(5, 0), sign_test(3, 3), sign_test(0, 0)) == (0.0625, 1.0, 1.0)
    main(sys.argv[1:] or sys.exit(__doc__))
