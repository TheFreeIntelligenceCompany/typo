# Compare Typo with other harnesses

[Harbor](https://github.com/harbor-framework/harbor) gives each harness the same task, container, time limit and model, and grades the result with the task's own tests. `compare.yaml` runs Typo, Pi, OpenCode 2, Claude Code and Codex on Terminal-Bench 2.1 (89 tasks) in Modal containers, through one OpenRouter key.

You need `uv`, a Modal sign-in (`~/.modal.toml`) and `OPENROUTER_API_KEY` in the environment. From this folder:

```sh
uv venv --python 3.12 .venv
uv pip install --python .venv/bin/python 'harbor[modal]==0.31.0'
export PYTHONPATH=$PWD HARBOR_TELEMETRY=0
env -u ANTHROPIC_API_KEY -u OPENAI_API_KEY .venv/bin/harbor run -c compare.yaml -y
python3 summarize.py "jobs/$(ls -t jobs | head -1)"
```

- **Fewer tasks:** add `task_names: ["*/fix-git", "*/regex-chess"]` under the dataset. Draw them at random, not by how Typo does on them.
- **Another model:** change every `model_name`.
- **Repeats:** raise `n_attempts`. One attempt at a few tasks only shows large differences.
- **A Typo version:** add `kwargs: {version: 0.1.44}` to its entry. The newest npm release is the default. Other harnesses take the same setting.
- **Several jobs:** `summarize.py` accepts more than one folder and counts them together, if the model and versions are the same.
- **Trying out a change before releasing it:** add `kwargs: {append_system_prompt: "..."}` to Typo's entry for prompt wording, `vision: true` to declare that the endpoint's model accepts images (Harbor writes a minimal model entry and cannot know), or `settings: {shellToolTimeoutSeconds: 600}` for a setting. Each one changes a released build from the outside, so a change can be measured before it is baked into one. Run the two arms as separate jobs on the same tasks, and include tasks the current build already passes, so a change that fixes one thing and breaks another shows up.

Every harness keeps its own prompt, tools and thinking level, so this compares them as they are installed. `typo_agent.py` installs Typo from npm and lets Harbor's Pi agent run it, since Typo takes Pi's flags and events.

The summary counts a crash or a timeout as a failure, unless the work already passed. It leaves out trials where the container, the installation, the grader or the model service failed, or the OpenRouter key ran out of money, and compares only tasks that were graded for every harness. Token counts come from each harness; the bill is on the OpenRouter and Modal pages.

If Harbor is killed, its containers end after eight hours at most. `modal container list` shows them.
