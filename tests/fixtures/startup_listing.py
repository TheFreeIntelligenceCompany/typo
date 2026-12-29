"""Exercise the interactive startup listing with files loaded from three source types."""
from pty_helpers import drain_wait

import json
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import tempfile
import time


# The developer's own credentials and settings must not reach this fixture.
# `TYPO_AGENT_DIR` outranks the `PI_CODING_AGENT_DIR` set below (`resources::agent_dir`) and
# `TYPO_OFFLINE` is honoured beside `PI_OFFLINE` (`resources::offline`), so both are dropped
# rather than pinned. Names are matched by shape, not listed: thirty key-shaped variables
# exist today. Tracked in #140.
def _inherited():
    return {k: v for k, v in os.environ.items()
            if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                "_CREDENTIALS", "_BASE_URL"))
                    or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                     "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                    or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))}

with tempfile.TemporaryDirectory() as tmp:
    home = Path(tmp).resolve()
    workspace = home / "work"
    agent = home / "agent"
    workspace.mkdir()
    (agent / "prompts").mkdir(parents=True)
    (agent / "prompts" / "summarize.md").write_text("Summarize the changes.")
    (workspace / "AGENTS.md").write_text("Project instructions")
    (workspace / "plugin.mjs").write_text("export default () => {}")
    env = dict(_inherited(), HOME=str(home), PI_CODING_AGENT_DIR=str(agent), NO_COLOR="1",
               OPENROUTER_API_KEY="fixture", TERM="xterm-256color")
    for quiet, verbose in [(None, False), (False, False), ("header", False), (True, True)]:
        (agent / "settings.json").write_text(json.dumps({} if quiet is None else {"quietStartup": quiet}))
        master, slave = pty.openpty()
        command = [sys.argv[1], "--offline", "--no-session", "--approve", "--tui-mode",
                   "regular", "--models", "openrouter/openai/gpt-4o-mini", "-e", "plugin.mjs"]
        if verbose:
            command.append("--verbose")
        proc = subprocess.Popen(command, stdin=slave, stdout=slave, stderr=slave,
                                cwd=workspace, env=env)
        os.close(slave)
        try:
            output = bytearray()
            deadline = time.monotonic() + 40
            while b"\x1b[7m \x1b[0m" not in output:
                assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], output
                output.extend(os.read(master, 32768))
            assert b"typo " in output, output
            if quiet in (None, "header"):
                for label in (b"Model scope:", b"[Context]", b"[Prompts]", b"[Extensions]"):
                    assert label not in output, output
            else:
                for label in (b"Model scope: openai/gpt-4o-mini", b"[Context]", b"AGENTS.md",
                              b"[Prompts]", b"/summarize", b"[Extensions]", b"plugin.mjs"):
                    assert label in output, (label, output)
                if verbose:
                    assert b"~/work/plugin.mjs" in output and b"~/work/AGENTS.md" in output, output
                else:
                    assert b"~/work/" not in output, output
            os.write(master, b"/quit\r")
            assert drain_wait(proc, 30, master) == 0
        finally:
            os.close(master)
            if proc.poll() is None:
                proc.kill()
                proc.wait()
