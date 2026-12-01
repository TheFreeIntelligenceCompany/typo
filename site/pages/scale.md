# Many agents

Each agent in a sandbox costs memory before it does any work. The smaller that cost, the more agents fit on the same machine.

## Twenty agents at once

{{charts:fleet_20.rss_mib,fleet_20.ready_seconds}}

## Hundreds of agents

{{scaletable}}

These agents were started and waiting. Once they work, model rate limits, builds and tests use memory and CPU too, and can easily matter more than the agent itself.

{{method}}

## With real work

In an earlier test, ten agents solved SQL tasks at once in a 6 GiB container. Typo's container peaked at 165–172 MiB and OpenCode's at 4,715–4,796 MiB. Both passed 20 of 20 tasks. On heavier code-repair tasks, where tests dominate memory, the gap was much smaller. [Read the evaluation](https://github.com/TheFreeIntelligenceCompany/typo/tree/main/docs/evaluation).

## Start a fleet

Run one `typo --mode rpc` process per agent and drive them from your own program.

```python
import json, subprocess

tasks = ["Summarize README.md", "List the TODO comments", "Explain the tests"]
agents = []
for task in tasks:
    agent = subprocess.Popen(
        ["typo", "--mode", "rpc", "--no-session", "--tools", "read,grep,find,ls"],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
    )
    agent.stdin.write(json.dumps({"type": "prompt", "message": task}) + "\n")
    agent.stdin.flush()
    agents.append(agent)

for task, agent in zip(tasks, agents):
    for line in agent.stdout:
        if json.loads(line).get("type") == "agent_settled":
            print("done:", task)
            break
    agent.stdin.close()
```

## Built-in subagents

Inside one session, Typo can also start its own [subagents](docs/using.html#subagents). Today one task tree is limited to 24 of them, 6 running at once, 3 levels deep. To run hundreds, start separate processes as above.
