# Status line

Add your own lines under the footer (the built-in directory, tokens and model rows). In `settings.json`:

```json
{ "statusLine": { "type": "command", "command": "~/bin/statusline.sh", "refreshInterval": 30 } }
```

`"statusLine": "~/bin/statusline.sh"` also works. The command runs in the background (never blocking the prompt) whenever its input changes, at most every 300 ms, and every `refreshInterval` seconds if you set one (use it for clocks or anything that changes by itself). It gets one JSON object on standard input and prints up to three lines; color escape sequences are kept and everything else (cursor moves, titles) is dropped. A command that fails or takes more than 3 seconds keeps the previous lines. Changes to the setting apply after `/reload`.

Input fields: `session_id`, `transcript_path`, `cwd`, `version`, `model` (`id`, `provider`, `display_name`), `workspace` (`current_dir`, `project_dir`), `git.branch`, `tokens` (`input`, `output`, `cache_read`, `cache_write`), `cost.total_cost_usd`, `context` (`window`, `used_percentage`), `permission_mode`. The shape follows Claude Code's, so its status line scripts mostly work as they are.

```sh
#!/bin/sh
# ~/bin/statusline.sh: model, context use and cost on one line
j=$(cat)
model=$(printf '%s' "$j" | jq -r .model.id)
pct=$(printf '%s' "$j" | jq -r '.context.used_percentage // 0 | floor')
cost=$(printf '%s' "$j" | jq -r '.cost.total_cost_usd')
printf '\033[2m%s · %s%% context · $%s\033[0m\n' "$model" "$pct" "$cost"
```
