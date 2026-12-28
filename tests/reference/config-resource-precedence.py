#!/usr/bin/env python3
"""Config/resource precedence parity: Pi 1.0.0 vs Rust.

Usage: python3 tests/reference/config-resource-precedence.py /path/to/pi target/debug/pi-port

No provider/network: each case runs `--mode rpc --no-session` and reads
`get_commands`, whose skill/prompt entries carry description + sourceInfo
(scope/source/origin/baseDir). The winner of a name collision is therefore
observable. Cases (upstream resourcePrecedenceRank + loader merge):

 1. project (.pi) beats user (agent) and package for skill + prompt
 2. user beats package when project resources are removed
 3. package wins when no top-level resource uses the name
 4. raw --skill/--prompt-template paths load unique names but lose collisions
 5. untrusted project hides project resources; user still beats package
 6. PI_CODING_AGENT_DIR as file:// URL resolves the same agent directory
 7. invalid global settings.json: both start, report it, keep auto resources

Expected winners are asserted for both binaries, and the normalized
winner description/scope/source must agree between binaries.
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


def run(binary, root, args, env_extra=None):
    agent = root / "agent"
    env = dict(
        # The developer's own credentials and settings must not reach this fixture.
        # `TYPO_AGENT_DIR` outranks the `PI_CODING_AGENT_DIR` set here (`resources::agent_dir`)
        # and `TYPO_OFFLINE` is honoured beside `PI_OFFLINE` (`resources::offline`), so both are
        # dropped rather than pinned: a case may set its own agent dir, and pinning overrode it.
        # Names are matched by shape, not listed: thirty key-shaped variables exist today.
        {k: v for k, v in os.environ.items()
                 if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                     "_CREDENTIALS", "_BASE_URL"))
                         or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                          "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                         or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))},
        USERPROFILE=str(root),
        HOME=str(root),
        PI_CODING_AGENT_DIR=str(agent),
        PI_OFFLINE="1",
        PI_SKIP_VERSION_CHECK="1",
    )
    env.pop("PI_CODING_AGENT_SESSION_DIR", None)
    env.pop("PI_PACKAGE_DIR", None)
    if env_extra:
        env.update(env_extra)
    proc = subprocess.run(
        [str(binary), "--mode", "rpc", "--no-session", *args],
        cwd=root / "project",
        env=env,
        input='{"type":"get_commands"}\n',
        text=True,
        capture_output=True,
        timeout=35,
    )
    assert proc.returncode == 0, (binary, proc.stdout, proc.stderr)
    commands = {}
    for line in proc.stdout.splitlines():
        try:
            record = json.loads(line)
        except json.JSONDecodeError:
            continue
        if record.get("command") == "get_commands" and record.get("success"):
            commands = {item["name"]: item for item in record["data"]["commands"]}
    return proc, commands


def winner(commands, name):
    item = commands.get(name)
    if item is None:
        return None
    info = item.get("sourceInfo") or {}
    return (item.get("description"), info.get("scope"), info.get("source"), info.get("origin"))


def setup(root):
    pkg = root / "agent" / "pkgs" / "collide"
    (pkg / "skills" / "collide").mkdir(parents=True)
    (pkg / "prompts").mkdir(parents=True)
    (root / "agent" / "skills" / "collide").mkdir(parents=True)
    (root / "agent" / "prompts").mkdir(parents=True)
    (root / "project" / ".pi" / "skills" / "collide").mkdir(parents=True)
    (root / "project" / ".pi" / "prompts").mkdir(parents=True)
    (pkg / "package.json").write_text(
        json.dumps({"pi": {"skills": ["skills"], "prompts": ["prompts"]}})
    )
    (pkg / "skills" / "collide" / "SKILL.md").write_text(
        "---\nname: collide\ndescription: package skill\n---\nPackage"
    )
    (pkg / "prompts" / "collide.md").write_text(
        "---\ndescription: package prompt\n---\nPackage"
    )
    (root / "agent" / "skills" / "collide" / "SKILL.md").write_text(
        "---\nname: collide\ndescription: user skill\n---\nUser"
    )
    (root / "agent" / "prompts" / "collide.md").write_text(
        "---\ndescription: user prompt\n---\nUser"
    )
    (root / "project" / ".pi" / "skills" / "collide" / "SKILL.md").write_text(
        "---\nname: collide\ndescription: project skill\n---\nProject"
    )
    (root / "project" / ".pi" / "prompts" / "collide.md").write_text(
        "---\ndescription: project prompt\n---\nProject"
    )
    (root / "agent" / "settings.json").write_text(json.dumps({"packages": ["pkgs/collide"]}))


def check(label, binary, cases):
    with tempfile.TemporaryDirectory() as td:
        root = Path(td).resolve()
        setup(root)
        # 1: project wins
        _, commands = run(binary, root, ["--approve"])
        cases.append((label, "project-skill", winner(commands, "skill:collide"),
                      ("project skill", "project", "auto", "top-level")))
        cases.append((label, "project-prompt", winner(commands, "collide"),
                      ("project prompt", "project", "auto", "top-level")))
        # 5: untrusted hides project; user wins over package
        _, commands = run(binary, root, ["--no-approve"])
        cases.append((label, "untrusted-skill", winner(commands, "skill:collide"),
                      ("user skill", "user", "auto", "top-level")))
        # 4: raw extra paths are last
        extra_skill = root / "extra" / "collide"
        extra_skill.mkdir(parents=True)
        (extra_skill / "SKILL.md").write_text(
            "---\nname: collide\ndescription: extra skill\n---\nExtra"
        )
        (extra_skill.parent / "unique").mkdir()
        (extra_skill.parent / "unique" / "SKILL.md").write_text(
            "---\nname: unique\ndescription: unique skill\n---\nUnique"
        )
        _, commands = run(binary, root, ["--approve", "--skill", str(extra_skill),
                                         "--skill", str(extra_skill.parent / "unique")])
        cases.append((label, "extra-loses", winner(commands, "skill:collide"),
                      ("project skill", "project", "auto", "top-level")))
        cases.append((label, "extra-unique-loads", winner(commands, "skill:unique") is not None, True))
        # 2: user wins when project removed
        shutil.rmtree(root / "project" / ".pi" / "skills")
        shutil.rmtree(root / "project" / ".pi" / "prompts")
        _, commands = run(binary, root, ["--approve"])
        cases.append((label, "user-skill", winner(commands, "skill:collide"),
                      ("user skill", "user", "auto", "top-level")))
        cases.append((label, "user-prompt", winner(commands, "collide"),
                      ("user prompt", "user", "auto", "top-level")))
        # 3: package wins when no top-level remains
        shutil.rmtree(root / "agent" / "skills")
        shutil.rmtree(root / "agent" / "prompts")
        _, commands = run(binary, root, ["--approve"])
        cases.append((label, "package-skill", winner(commands, "skill:collide"),
                      ("package skill", "user", "pkgs/collide", "package")))
        cases.append((label, "package-prompt", winner(commands, "collide"),
                      ("package prompt", "user", "pkgs/collide", "package")))
        # 6: file:// agent dir
        _, commands = run(binary, root, ["--approve"],
                          {"PI_CODING_AGENT_DIR": (root / "agent").as_uri()})
        cases.append((label, "fileurl-agent", winner(commands, "skill:collide"),
                      ("package skill", "user", "pkgs/collide", "package")))
        # 7: invalid global settings still starts and reports the file
        (root / "agent" / "settings.json").write_text("{ invalid json")
        proc, commands = run(binary, root, ["--approve"])
        combined = proc.stdout + proc.stderr
        cases.append((label, "invalid-settings-reported", "Invalid settings" in combined, True))
        # Global scope fell back to defaults, so its package list is gone;
        # startup still succeeds and serves commands (builtins present).
        cases.append((label, "invalid-settings-still-loads", len(commands) > 0, True))
        cases.append((label, "invalid-settings-drops-global-packages",
                      winner(commands, "skill:collide"), None))


def main():
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    cases = []
    results = {}
    for label, binary in (("pi", sys.argv[1]), ("rust", sys.argv[2])):
        check(label, binary, cases)
    failures = []
    for label, name, actual, expected in cases:
        results.setdefault(name, {})[label] = actual
        if actual != expected:
            failures.append(f"{label} {name}: expected {expected!r}, got {actual!r}")
    for name in sorted(results):
        print(f"{name}: pi={results[name].get('pi')!r} rust={results[name].get('rust')!r}")
    if failures:
        print("\nFAILURES:")
        print("\n".join(failures))
        raise SystemExit(1)
    print(f"OK: {len(cases)} case assertions matched Pi 1.0.0 precedence")


if __name__ == "__main__":
    main()
