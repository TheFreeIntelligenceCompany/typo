# Permissions

Modes (`permissionMode` in `settings.json`, or `~/.typo/agent/permissions.json`):
- `unrestricted`: run everything
- `ask`: ask before writes, shell commands and other changes
- `auto`: allow what a built-in classifier calls safe, ask otherwise
- `read-only`: refuse anything that changes state

`permissions.json` can hold `allow`, `ask` and `deny` rules. A project's `.pi/permissions.json` can only tighten what the global file allows.

In `ask`, `auto` and `read-only` a hard safety floor always applies: no destructive `rm` on root or home, no piping a download into a shell, no raw disk writes, and no access to credential files (`auth.json`, `secrets.json`, SSH private keys) or `typo secret get`.

Sessions started by an editor over ACP begin in `ask` unless you configured a mode.
