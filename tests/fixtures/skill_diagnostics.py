"""Exercise ordered skill diagnostics, collisions, labels, and quiet startup."""
import fcntl
import json
import os
from pathlib import Path
import pty
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time


def skill(directory: Path, name: str, description: str = "fixture skill", extra: str = "") -> None:
    directory.mkdir(parents=True)
    (directory / "SKILL.md").write_text(
        f"---\nname: {name}\ndescription: {description}\n{extra}---\nbody\n"
    )


def run(binary: str, workspace: Path, home: Path, agent: Path, env: dict) -> bytes:
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 60, 140, 0, 0))
    command = [
        binary,
        "--offline",
        "--no-session",
        "--approve",
        "--tui-mode",
        "regular",
        "--models",
        "openrouter/openai/gpt-4o-mini",
        "--skill",
        str(home / "missing.md"),
        "--skill",
        str(home / "note.txt"),
    ]
    proc = subprocess.Popen(
        command,
        stdin=slave,
        stdout=slave,
        stderr=slave,
        cwd=workspace,
        env=env,
    )
    os.close(slave)
    try:
        output = bytearray()
        deadline = time.monotonic() + 40
        # The official TUI does not emit the port's literal "> " prompt, so
        # wait for the complete diagnostics block instead.
        while b"skill path is not a markdown file" not in output:
            assert select.select(
                [master], [], [], max(0, deadline - time.monotonic())
            )[0], output
            output.extend(os.read(master, 32768))
        # Let the remaining startup repaint settle before stopping the process.
        while select.select([master], [], [], 1)[0]:
            output.extend(os.read(master, 32768))
        return bytes(output)
    finally:
        os.close(master)
        if proc.poll() is None:
            proc.kill()
            proc.wait()


with tempfile.TemporaryDirectory() as tmp:
    home = Path(tmp).resolve()
    workspace = home / "work"
    agent = home / "agent"
    workspace.mkdir()
    skills = agent / "skills"
    skill(skills / "invalid-name", "Bad_Name")
    skill(skills / "valid", "valid")
    skill(skills / "long-name", "this-is-a-very-long-skill-name-that-exceeds-the-sixty-four-character-limit-set-by-the-standard")
    skill(skills / "same", "same", "user same")
    project_same = workspace / ".pi" / "skills" / "same"
    skill(project_same, "same", "project same")
    for relative, text in [
        ("invalid-yaml", "---\nname: invalid-yaml\ndescription: [unclosed bracket\n---\n"),
        ("missing", "---\nname: missing\n---\n"),
        ("unclosed", "---\nname: unclosed\ndescription: x\n"),
    ]:
        directory = skills / relative
        directory.mkdir(parents=True)
        (directory / "SKILL.md").write_text(text)
    (home / "note.txt").write_text("not a skill")

    env = dict(
        {key: os.environ[key] for key in ("PATH", "TMPDIR", "LANG") if key in os.environ},
        HOME=str(home),
        PI_CODING_AGENT_DIR=str(agent),
        NO_COLOR="1",
        OPENROUTER_API_KEY="fixture",
        TERM="xterm-256color",
    )

    settings = agent / "settings.json"
    for quiet in (False, True):
        settings.write_text(json.dumps({"quietStartup": quiet}))
        output = run(sys.argv[1], workspace, home, agent, env)
        if quiet:
            assert b"[Skill conflicts]" in output, output
            assert b"[Skills]" not in output, output
            assert b'name contains invalid characters' in output, output
            assert b'"same" collision:' in output, output
            continue

        assert b"[Skills]" in output, output
        assert b"[Skill conflicts]" in output, output
        lowered = output.lower()
        for expected in [
            b'"same" collision:',
            b"auto (project) ~/work/.pi/skills/same/SKILL.md",
            b"~/agent/skills/same/SKILL.md (skipped)",
            b"auto (user) ~/agent/skills/invalid-name/SKILL.md",
            b"name contains invalid characters (must be lowercase a-z, 0-9, hyphens only)",
            b"~/agent/skills/invalid-yaml/SKILL.md",
            b"the front matter could not be read:",
            b"Flow sequence in block collection must be sufficiently indented and end with a ]",
            b"~/agent/skills/missing/SKILL.md",
            b"description is required",
            b"auto (user) ~/agent/skills/long-name/SKILL.md",
            b"name exceeds 64 characters (94)",
            b"no closing `---` line follows the one on line 1",
            b"~/missing.md",
            b"skill path does not exist",
            b"~/note.txt",
            b"skill path is not a markdown file",
        ]:
            assert expected.lower() in lowered, (expected, output)

        diagnostics = output[output.index(b"[Skill conflicts]") :]
        order = [
            diagnostics.index(item)
            for item in [
                b'"same" collision:',
                *(f"{p.name}/SKILL.md".encode() for p in skills.iterdir()
                  if p.name in {"invalid-name", "invalid-yaml", "missing", "long-name"}),
                b"~/missing.md",
                b"~/note.txt",
            ]
        ]
        assert order == sorted(order), order
