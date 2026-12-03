# Walk Report: STORY-034 (`TMP-06-3`) — Manage Stdio & Streamable HTTP MCP Servers via `typo mcp` CLI

- **Story ID:** `STORY-034` (`TMP-06-3`)
- **Status:** `pass` (with 1 low-severity UX polish finding)
- **Walk Mode:** Automated CLI integration walk against isolated `TYPO_AGENT_DIR`, untrusted project workspace, local Python stdio MCP server (`mock_mcp_stdio.py`), and two local Python Streamable HTTP MCP servers (authenticated bearer endpoint + `401 Unauthorized` OAuth endpoint).

---

## Step-by-Step Results

1. **Empty `typo mcp list`** ([step-01-empty_list.txt](screens/step-01-empty_list.txt)):
   - Exit `0`. Printed `No MCP servers configured. Add them to <agent_dir>/mcp.json or .pi/mcp.json.`
2. **Add global stdio server `docs`** ([step-02-add_global_stdio.txt](screens/step-02-add_global_stdio.txt)):
   - Command: `typo mcp add docs --env DOCS_MODE=strict --cwd .../fixtures --description "Internal API docs" -- python3 mock_mcp_stdio.py docs`
   - Exit `0`. Printed `Added global MCP server "docs" in <agent_dir>/mcp.json.` and `Check it with: typo mcp list`. Verified `command`, `args`, `env`, `cwd`, and `description` persisted cleanly in `mcp.json`.
3. **Add global Streamable HTTP servers (`tracker` bearer & `linear-oauth` OAuth)** ([step-03-add_http_bearer.txt](screens/step-03-add_http_bearer.txt), [step-04-add_http_oauth.txt](screens/step-04-add_http_oauth.txt)):
   - `tracker`: Exit `0`, saved `headers.X-Workspace: "core"`, `headers.Authorization: "Bearer ${TRACKER_TOKEN}"`, `exposure: "deferred"`, and omitted the `typo mcp login` hint because `Authorization` was already configured.
   - `linear-oauth`: Exit `0`, saved `oauth: { clientId: "cli-123", callbackPort: 8765 }` and appended `. If it requires sign-in: typo mcp login linear-oauth`.
4. **Conflicting & invalid transport flag validation** ([step-05-invalid_flags.txt](screens/step-05-invalid_flags.txt)):
   - All 8 invalid invocations exited `1` with clear, specific error messages:
     - `--url` + `-- cmd` → `Usage: typo mcp add <server> [options] (--url <url> | -- <command> [args...])`
     - `--url` + `--env` → `--env only applies to stdio servers.`
     - `--url` + `--cwd` → `--cwd only applies to stdio servers.`
     - `--header` + `-- cmd` → `--header only applies to HTTP servers (--url).`
     - `--bearer-token-env-var` + `-- cmd` → `--bearer-token-env-var only applies to HTTP servers (--url).`
     - `--oauth-client-id` + `-- cmd` → `--oauth-client-id only applies to HTTP servers (--url).`
     - `--env MALFORMED` → `--env expects KEY=VALUE, got "MALFORMED".`
     - `"bad name!"` → `invalid server name "bad name!" (use letters, digits, "_" and "-")`
5. **Add project-local server (`-l`) in untrusted project** ([step-06-add_local_untrusted.txt](screens/step-06-add_local_untrusted.txt)):
   - Exit `0`. Wrote `<cwd>/.pi/mcp.json`, printed `Added project MCP server "local-db" in <cwd>/.pi/mcp.json.`, and printed the untrusted project warning.
6. **Inspect with `typo mcp list` & `typo mcp list --json`** ([step-07-list_human.txt](screens/step-07-list_human.txt), [step-08-list_json_with_401.txt](screens/step-08-list_json_with_401.txt)):
   - Verified `tracker` received expanded `authorization: Bearer secret-tok-123` and `x-workspace: core` HTTP headers.
   - `docs` reported `state: "connected"`, `4 tools`, `resources: 1`, `resourceTemplates: 0`.
   - `tracker` reported `state: "connected"`, `2 tools`, `exposure: "deferred"`.
   - `linear-oauth` reported `state: "needs-auth"` (human-readable: `sign in with: typo mcp login linear-oauth`), causing exit code `1`.
   - JSON included `"note"` warning that `.pi/mcp.json` is ignored because the project is not trusted.
7. **Replace existing server** ([step-09-replace_existing_docs.txt](screens/step-09-replace_existing_docs.txt)):
   - Re-adding `docs` with `--exposure direct` printed `Replaced global MCP server "docs" in <agent_dir>/mcp.json.` and exited `0`.
8. **Cross-scope removal** ([step-10-remove_wrong_scope.txt](screens/step-10-remove_wrong_scope.txt), [step-11-remove_local.txt](screens/step-11-remove_local.txt), [step-12-remove_global_docs.txt](screens/step-12-remove_global_docs.txt)):
   - `typo mcp remove local-db` failed (exit `1`) with actionable hint: `No global MCP server named "local-db" in <agent_dir>/mcp.json. It is defined in <cwd>/.pi/mcp.json; use --local.`
   - `typo mcp remove local-db -l` succeeded (exit `0`).
   - `typo mcp remove docs` succeeded (exit `0`).
9. **OAuth `logout` & non-OAuth errors** ([step-13-logout_oauth.txt](screens/step-13-logout_oauth.txt), [step-14-logout_bearer_tracker.txt](screens/step-14-logout_bearer_tracker.txt), [step-15-login_unknown.txt](screens/step-15-login_unknown.txt), [step-16-logout_stdio.txt](screens/step-16-logout_stdio.txt)):
   - `typo mcp logout linear-oauth` exited `0` (`No stored credentials for MCP server "linear-oauth".`).
   - `typo mcp logout tracker` and `typo mcp logout docs2` both exited `1` with `does not use OAuth. Only HTTP servers without an Authorization header do.`
   - `typo mcp login unknown` exited `1` listing configured servers (`Configured: tracker, linear-oauth.`), though it still appended the untrusted `.pi/mcp.json` warning even after `local-db` had been removed (**Finding F-STORY-034-001**).
10. **Healthy `typo mcp list --json` exit `0` & config edge cases** ([step-17-list_json_all_healthy.txt](screens/step-17-list_json_all_healthy.txt), [step-18-edge_sse_and_name_collision.txt](screens/step-18-edge_sse_and_name_collision.txt)):
    - After removing `linear-oauth`, `typo mcp list --json` exited `0` with both `tracker` and `docs2` connected.
    - Legacy `"type": "sse"` reported `legacy SSE transport is not supported; use the streamable HTTP URL` in `errors` and exited `1`.
    - Defining both `my-docs` and `my_docs` reported `server "my_docs" conflicts with "my-docs"` in `errors` and exited `1`.

---

## UX Audit Summary

| Criterion | Score | Notes |
|-----------|-------|-------|
| Simplicity & Happy Path Clarity | pass | Clear next-step hints (`Check it with: typo mcp list`, `use --local`, `sign in with: typo mcp login ...`). |
| Error Handling | pass | All mutually exclusive flag errors, malformed `--env`, invalid names, legacy SSE, and name collisions produce crisp, actionable messages. |
| Empty / Post-Removal States | warn | Removing the last project-local server leaves an empty `.pi/mcp.json` that still triggers untrusted-project warnings on every subsequent `list` / `login` command. |

---

## Flow Log
- **Planned vs. Actual Steps:** All 18 CLI subcommand scenarios passed on first execution with zero retries or ambiguities.
- **Hesitations / Friction:** Seeing the `.pi/mcp.json is ignored because the project is not trusted` warning persist after removing `local-db` was mildly surprising because no project-local servers remained.
- **Duplicated Info / Re-entry:** None.
