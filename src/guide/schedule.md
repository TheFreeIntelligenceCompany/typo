# Scheduled jobs and triggers

Two ways to start a Typo run without anyone typing: on a schedule (`typo cron`), and when another app calls in (`typo trigger`). Both start a headless `typo -p` with the prompt you give, keep every run's output in `~/.typo/agent/automation/runs/`, run one at a time per job, and stop a run that overstays its timeout.

Nobody is there to approve anything in these runs, so each job has a **permission mode** (`--permission-mode`): `read-only`, `auto` (the default for cron), `ask` or `unrestricted`. Anything that would need approval is refused. Triggers default to `read-only` because their prompt includes text from outside.

Scheduled runs do not see your shell's environment variables. Keep API keys in `/login` (auth.json) or in the vault (`typo secret set NAME` for a `$NAME` in models.json).

## typo cron

```sh
typo cron add '0 9 * * 1-5' 'Summarize yesterday’s commits and flag risky ones' --name standup --permission-mode auto
typo cron list                      # jobs, next run, last result
typo cron run standup               # run it now and wait
typo cron logs standup              # the latest run's output (--list, --last N)
typo cron pause standup             # and: resume, rm, show, next
typo cron install                   # once: launchd (macOS) or cron (Linux) runs `typo cron tick` every minute
typo cron status
```

The schedule is an interval (`30s`, `5m`, `2h`) or a five-field cron expression in local time. When the clocks change, a fixed time that happens twice runs once, and one that is skipped runs as the clocks move. As in cron, when both the day of month and the day of week are restricted (neither starts with `*`), a day matching either one runs. Job names are unique: without `--name` a job is named after the prompt's first four words, and a name already in use is refused (the error gives that job's id). A job that was missed while the computer slept runs once when it wakes, not once per missed time. Interrupting `typo cron run` or `typo trigger serve` (Ctrl-C, or a stop request) stops the runs it started. Add `--cwd`, `--model provider/model`, `--tools read,grep`, `--timeout 10m` or `--max-runs 5` as needed. A model that Typo's list does not have is accepted with a warning, as a provider can offer newer ones; one from an unknown provider is refused. A job that has used all its runs cannot be resumed: remove and add it again, or have the agent raise its `max_runs`.

The `scheduled_job` tool does the same from a session (actions: list, create, show, update, pause, resume, delete, run, logs). A relative folder it gives is under the session's folder. A job it creates is read-only unless a mode is requested, and never gets more freedom than the session that created it. In a project with its own permission rules, permission settings or hooks, the tool cannot give a job another folder. `cron_create` is different: it loops inside the open session only.

## typo trigger

```sh
typo trigger add deploy 'A deploy of {{body.service}} finished with {{body.status}}. Summarize and say what to check.' --cwd ~/work/app
typo trigger serve            # listens on 127.0.0.1:7717
```

`add` stores a generated bearer token in the vault and shows it once on a terminal. A generated token never replaces an existing one: when two names would share a vault name (`a-b` and `a_b`), the later one gets a numbered name. Re-adding the same name updates the trigger but keeps its credentials, so existing callers keep working; pass `--token-secret` or `--hmac-secret` to change them. A secret named with those flags must already exist (`typo secret set NAME`). `typo trigger rm` also deletes the token `add` generated; a secret you named yourself stays in the vault. `--model provider/model` is checked as for `typo cron add`: an unknown provider is refused, a model the list lacks is accepted with a warning. Other apps call:

```sh
curl -X POST 'http://127.0.0.1:7717/trigger/deploy?wait=1' \
  -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  -d '{"service":"api","status":"failed"}'
```

- `202` and a log path: started in the background. With `?wait=1`: `200` and the result once the run ends.
- `401`: wrong or missing credentials (also for a trigger that does not exist). `409`: the previous run is still going. `413`: body over 1 MiB.
- GitHub-style webhooks: `--hmac-secret NAME` verifies `X-Hub-Signature-256` (or `X-Typo-Signature`), HMAC-SHA256 over the body, with the key from the vault.
- The prompt template can use `{{body}}`, `{{body.field.sub}}` (`{{body.items.0.id}}` for arrays), `{{header.x-name}}` and `{{query.name}}`.
- It listens on loopback only unless you pass `--bind`. Reaching it from the internet needs TLS in front (a reverse proxy or tunnel): tokens are sent in cleartext.
- The body is untrusted text going into a prompt. Keep triggers read-only unless the caller is trusted.

`typo trigger fire NAME --data '{...}'` runs one without HTTP, for testing.

To keep the listener running, `typo trigger install` registers it with launchd (macOS) or as a systemd user unit (Linux): it starts at login and is restarted if it stops, with output in `automation/trigger.log`. Pass `--port N` or `--bind ADDR` to `install` to change where it listens. `typo trigger status` and `typo trigger uninstall` do what they say.
