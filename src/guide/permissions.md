# Permissions

Modes (`permissionMode` in `settings.json`, or `~/.typo/agent/permissions.json`):
- `unrestricted`: run everything
- `ask`: ask before writes, shell commands and other changes
- `auto`: allow what a built-in classifier calls safe, ask otherwise
- `read-only`: refuse anything that changes state

`permissions.json` can hold `allow`, `ask` and `deny` rules. A project's `.pi/permissions.json` can only tighten what the global file allows.

A rule's `path` is matched after the path is resolved (relative to the working folder, `..` collapsed, symlinks followed), so `deny` covers `./x`, `d/../x` and symlinks to `x`. An `allow` path rule never covers a path containing `..` or a symlink that leads outside it. `command` rules are plain text globs and are easy to get around (`/bin/rm` instead of `rm`); they are not a security boundary.

In `ask`, `auto` and `read-only` a hard safety floor always applies: no destructive `rm` on root or home, no piping a download into a shell, no raw disk writes, and no access to credential files (`auth.json`, `secrets.json`, SSH private keys) or `typo secret get`. Access to `auth.json` and `secrets.json` is refused in `unrestricted` mode too. For shell commands that check is best effort: it follows relative paths, `cd`, symlinks and globs, but a command that builds the path at run time can get past it.

Sessions started by an editor over ACP begin in `ask` unless you configured a mode.
