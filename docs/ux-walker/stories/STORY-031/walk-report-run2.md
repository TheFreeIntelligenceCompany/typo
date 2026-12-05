# STORY-031 walk report, run 2 (live binary, HEAD 1aaf2b2, tmux 120x36 unless noted)

Verdict: WARN

Startup diagnostics for settings.json and models.json are now visible in the fullscreen UI; /settings toggle on corrupt settings keeps the layout and the file untouched; auth check exits 2; legacy migration works (commands->prompts, hooks warning, queueMode/websockets/skills keys migrated). /reload does not report a broken models.json.

No model calls were needed. Isolated HOME, TYPO_AGENT_DIR under the scratchpad.

## Findings
- F2-031-1 [high] open (prev F-031-001): Startup warnings are fixed, but /reload with a still-broken models.json shows only 'Reloaded keybindings, ... context files' and no models.json error, so the user is told everything reloaded while custom models stay broken (story step 5 expects the error again). Unverified whether /reload reads models.json at all.
- F2-031-2 [high] fixed (prev F-031-002): Layout collapse / garbled error on settings toggle
- F2-031-3 [low] open (prev None): Toggling a setting with corrupt settings.json closes /settings and shows only '<path>: Unexpected end of JSON' with no hint to fix the file.
- F2-031-4 [low] open (prev None): Corrupt auth.json makes typo exit 1 at startup (non-interactive print of the parse error), unlike settings/models which fall back.

Pane captures: screens-run2/
