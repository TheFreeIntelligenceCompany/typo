#!/usr/bin/env python3
"""Compare prompt-template hints in the real completion menu and RPC command list."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from pty_cells import Pty

# The first five cover the argument-hint cases in prompt-templates.test.ts.
CASES = {
    "pr": ("<PR-URL>", "Review PRs from URLs with structured issue and code analysis"),
    "wr": ("[instructions]", "Finish the current task end-to-end with changelog, commit, and push"),
    "cl": (None, "Audit changelog entries before release"),
    "empty": ("", "A command with empty hint"),
    "issue": ("<issue>", "Analyze GitHub issues (bugs or feature requests)"),
    "number": (42, "A non-string hint"),
}


def check(exe, root):
    prompts = root / "prompts"
    prompts.mkdir()
    for name, (hint, description) in CASES.items():
        field = "" if hint is None else f"argument-hint: {json.dumps(hint)}\n"
        (prompts / f"zzhint-{name}.md").write_text(f"---\ndescription: {description}\n{field}---\nBody")
    fallback = {
        "one-bom": ("\ufeff\ufeffbody\nsecond", "\ufeffbody"),
        "nel": ("\u0085\nsecond", "\u0085"),
        "trim": ("---\n---\n\ufeff\u0085body\u0085\ufeff", "\u0085body\u0085"),
    }
    for name, (body, _) in fallback.items():
        (prompts / f"{name}.md").write_text(body)
    (prompts / "invalid.md").write_text("---\ndescription: Broken: unquoted colon\n---\nDo something.\n")
    (root / "settings.json").write_text(json.dumps({"autocompleteMaxVisible": 12, "quietStartup": True}))
    env = {"HOME": str(root), "PI_CODING_AGENT_DIR": str(root), "PATH": os.environ["PATH"],
           "TERM": "xterm-256color", "PI_OFFLINE": "1"}
    args = ["--offline", "--no-session", "-ne"]
    result = subprocess.run([exe, *args, "--mode", "rpc"], cwd=root, env=env, check=True,
                            text=True, capture_output=True, timeout=30,
                            input='{"type":"get_commands","id":"probe"}\n')
    replies = (json.loads(line) for line in result.stdout.split("\n") if line)
    reply = next(message for message in replies if message.get("id") == "probe")
    commands = {cmd["name"]: cmd for cmd in reply["data"]["commands"]}
    assert "invalid" not in commands and not result.stderr, result.stderr
    for name, (_, desc) in fallback.items():
        assert commands[name]["description"] == desc, (name, commands[name])
    for name, (_, desc) in CASES.items():
        cmd = commands[f"zzhint-{name}"]
        assert cmd["description"] == desc and "argumentHint" not in cmd, cmd

    for mode in ("regular", "fullscreen"):
        tty = Pty(exe, [*args, "--tui-mode", mode], env, root, 160, 32)
        try:
            assert tty.settle(0.4, 20), f"{mode}: no startup frame"
            startup = "\n".join(row["text"] for row in tty.screen.all_rows())
            for diagnostic in ("[Prompt conflicts]", "~/prompts/invalid.md",
                               "Nested mappings are not allowed in compact mappings at line 1, column 14:"):
                assert diagnostic in startup, (mode, diagnostic, startup)
            tty.send(b"/zzhint")
            lines = [row["text"] for row in tty.screen.snapshot()]
            for name, (hint, desc) in CASES.items():
                prefix = f"{hint} — " if isinstance(hint, str) and hint else ""
                expected = f"{prefix}[u] {desc}"
                row = next((v for v in lines if f"zzhint-{name} " in v), "")
                _, _, detail = row.partition(f"zzhint-{name} ")
                assert detail.strip() == expected, (mode, name, detail.strip(), expected, lines)
        finally:
            tty.close()


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("Usage: prompt-template-hints.py PI_REFERENCE PI_RUST")
    for binary in sys.argv[1:]:
        with tempfile.TemporaryDirectory() as tmp:
            check(str(Path(binary).resolve()), Path(tmp))
        print(f"PASS {binary}: command list and both terminal modes")
