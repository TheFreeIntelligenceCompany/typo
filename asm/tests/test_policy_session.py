"""Hooks of a session's life and the commands /permissions and /hooks, beside the Rust
executable. No model is needed: the provider's address refuses at once."""
import json
import os
import time

import turns
from support import same
from test_tui import keys, type_text


def hook(command, **extra):
    return [{"hooks": [{"type": "command", "command": command, **extra}]}]


def prompted(case, hooks, flags=()):
    """A print run of each program with these hooks; returns (code, stderr, user texts, side)."""
    out = []
    for side in turns.sides(case, settings={"hooks": hooks, "retry": {"enabled": False}}, url=turns.CLOSED["url"]):
        done = side.run("-ns", *flags, "-p", "hello", input=b"")
        users = []
        if side.sessions():
            for entry in side.session():
                message = entry.get("message", {})
                if message.get("role") == "user":
                    content = message["content"]
                    users.append(content if isinstance(content, str) else "".join(p.get("text", "") for p in content))
        out.append((done.code, turns.plain(done.err.decode(), side), users, side))
    return out


def test_a_hook_adds_context_to_a_prompt(case):
    ours, theirs = prompted(case, {"SessionStart": hook("echo from the start"),
                                   "UserPromptSubmit": hook("""printf '{"hookSpecificOutput":{"additionalContext":"and this"}}'""")})
    same(ours[2], theirs[2], "the message")
    same(ours[2], ["hello\n\nfrom the start\n\nand this"], "the message")


def test_a_hook_blocks_a_prompt(case):
    ours, theirs = prompted(case, {"UserPromptSubmit": hook("echo not now >&2; exit 2")})
    same(ours[:3], theirs[:3], "blocked")
    assert "Prompt blocked by a hook: not now" in ours[1], ours


def test_hook_failures_and_settings_problems_are_reported(case):
    for hooks in ({"UserPromptSubmit": hook("echo oops >&2; exit 1")},
                  {"UserPromptSubmit": hook("sleep 5", timeout=0.5)},
                  {"Nope": hook("x")}, {"PreToolUse": {}}, {"PreToolUse": [{"command": "x"}]},
                  {"PreToolUse": [{"matcher": 5, "hooks": [{"command": "x"}]}]},
                  {"PreToolUse": [{"hooks": [{"type": "prompt", "command": "x"}]}]},
                  {"PreToolUse": hook("x", timeout="5")}):
        ours, theirs = prompted(case, hooks)
        same(ours[:2], theirs[:2], str(hooks))


def test_what_hooks_read_and_when_a_session_ends(case):
    record = 'cat >> "$HOME/seen"; echo >> "$HOME/seen"; echo "$TYPO_HOOK_EVENT $CLAUDE_PROJECT_DIR" >> "$HOME/env"'
    ours, theirs = prompted(case, {name: hook(record) for name in ("SessionStart", "UserPromptSubmit", "SessionEnd")})
    seen = []
    for run in (ours, theirs):
        side = run[3]
        with open(f"{side.home}/seen") as file:
            payloads = [json.loads(line) for line in file if line.strip()]
        for payload in payloads:
            for key in ("session_id", "transcript_path"):
                if key in payload:
                    payload[key] = "*"
        with open(f"{side.home}/env") as file:
            seen.append(turns.plain([payloads, file.read()], side))
    same(*seen)


COMMANDS = ["/permissions status", "/permissions ask", "/permissions save", "/permissions read-only",
            "/permissions forget edit", "/permissions nonsense", "/permissions reload", "/hooks"]


def transcript(screen):
    """What the screen says, without boxes, the footer and line breaks."""
    return " ".join(screen.split())


def test_commands_in_the_terminal(case):
    wanted = {
        "/permissions status": ["Permission mode: Run freely (unrestricted)", "Rules: 1 deny, 1 allow, 0 ask",
                                "Allowed until you exit: nothing.", "Look only: read-only tools and nothing else"],
        "/permissions ask": ["Permission mode: Ask me first (ask). Lasts until you exit; /permissions save keeps it."],
        "/permissions save": ["Saved `ask` as permissionMode in settings.json; new typo runs start in it."],
        "/permissions read-only": ["Permission mode: Look only (read-only)."],
        "/permissions forget edit": ["edit was not allowed for this session."],
        "/permissions nonsense": ["Unknown /permissions argument `nonsense`. Use `status`, `reload`"],
        "/permissions reload": ["Rules reloaded. Mode is still Look only (read-only)."],
        "/hooks": ["2 hooks:", "Stop true (user, 60s)", "PreToolUse [bash] echo (user, 5s)"],
    }
    rules = {"deny": [{"tool": "write"}], "allow": [{"tool": "read"}]}
    hooks = {"Stop": hook("true"), "PreToolUse": [{"matcher": "bash", "hooks": [{"command": "echo", "timeout": 5}]}]}
    for side in turns.sides(case, settings={"hooks": hooks, "freeModeAtStartup": False}, url=turns.CLOSED["url"]):
        with open(f"{side.agent}/permissions.json", "w") as file:
            json.dump(rules, file)
        env = " ".join(f"{name}='{value}'" for name, value in side.env.items() if name != "TMUX_TMPDIR")
        pane = case.terminal(f"cd {side.work} && env -i {env} TERM=xterm-256color {side.program} -ns --tui-mode regular",
                             columns=140, rows=200)
        case.wait_screen(pane, "small")
        time.sleep(0.5)
        for command in COMMANDS:
            type_text(case, pane, command)
            keys(case, pane, "Enter")
            for text in wanted[command]:
                end = time.monotonic() + 20
                while " ".join(text.split()) not in transcript(case.screen(pane)):
                    assert time.monotonic() < end, f"{side.name} {command}: {text!r}\n{case.screen(pane)}"
                    time.sleep(0.05)
        with open(f"{side.agent}/settings.json") as file:
            assert json.load(file)["permissionMode"] == "ask", side.name
        case.tmux("kill-session", "-t", pane)


def test_matchers(case):
    """The matcher is a regular expression over the whole name, any letter case; SessionStart's
    name is `startup`."""
    matchers = ["", "*", "startup", "STARTUP", "start", "tartup", "start.*", "x|startup", "(?:st|x)artup",
                "s[t]art[^x]p", "s[a-z]{6}", "s\\w+", "s\\d+", "st.r?t{1,2}up", "startup|", "(startup", "a{,}", "*x",
                "resume", ".+?"]
    groups = [{"matcher": m, "hooks": [{"command": f"echo m{n}"}]} for n, m in enumerate(matchers)]
    ours, theirs = prompted(case, {"SessionStart": groups})
    # why a pattern does not parse is worded by the Rust regex library and not copied
    import re
    same(*(re.sub(r"(invalid matcher `[^`]*`): .*", r"\1", run[1]) for run in (ours, theirs)))
    same(ours[2], theirs[2], "which ran")


def test_spending_limit_of_a_continued_session(case):
    """What the session's replies cost counts; no request is made past the limit."""
    cost = {"input": 3, "output": 15, "cacheRead": 0, "cacheWrite": 0}
    for flags in (["--spend-limit", "1"], ["--spend-limit", "9"], ["--spend-limit", "0.5"]):
        seen = []
        for side in turns.sides(case, model={"cost": cost}, settings={"retry": {"enabled": False}},
                                url=turns.CLOSED["url"]):
            path = f"{side.work}/old.jsonl"
            stamp = "2026-01-01T00:00:00.000Z"
            usage = {"input": 1, "output": 1, "cacheRead": 0, "cacheWrite": 0, "totalTokens": 2,
                     "cost": {"input": 0, "output": 2.5, "cacheRead": 0, "cacheWrite": 0, "total": 2.5}}
            lines = [{"type": "session", "version": 3, "id": "0198a000-0000-7000-8000-000000000001",
                      "timestamp": stamp, "cwd": side.work},
                     {"type": "message", "id": "aaaaaaaa", "parentId": None, "timestamp": stamp,
                      "message": {"role": "user", "content": "hi", "timestamp": 1}},
                     {"type": "message", "id": "bbbbbbbb", "parentId": "aaaaaaaa", "timestamp": stamp,
                      "message": {"role": "assistant", "content": [{"type": "text", "text": "yo"}],
                                  "api": "openai-completions", "provider": "local", "model": "small",
                                  "usage": usage, "stopReason": "stop", "timestamp": 2}}]
            with open(path, "w") as file:
                file.write("".join(json.dumps(line) + "\n" for line in lines))
            done = side.run("-ns", *flags, "--session", path, "-p", "hello", input=b"")
            seen.append((done.code, done.out.decode(), turns.plain(done.err.decode(), side)))
        same(seen[0], seen[1], str(flags))
