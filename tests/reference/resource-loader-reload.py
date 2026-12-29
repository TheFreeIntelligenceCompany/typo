#!/usr/bin/env python3
"""Resource-loader startup, reload, and built-in selection parity.

Usage: python3 tests/reference/resource-loader-reload.py /path/to/pi target/debug/pi-port

No provider or network calls are made.  Each binary gets a private HOME/agent
directory and starts in RPC mode with `--no-session --approve`.

The reload scenario registers an extension command that calls `ctx.reload()`,
then changes user, project, package, and settings state on disk between
`get_commands` calls.  `get_commands` exposes the merged skills, prompts, and
extension commands with their sourceInfo, so the effect of every reload is
observable in the same process.

The built-in checks cover settings/user/project precedence, `-ne`, explicit
`-e builtin:<name>` selection, an unknown built-in name, a third-party /mcp
replacement, and an unparsable package manifest.
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path


# The developer's own credentials and settings must not reach this script.
# `TYPO_AGENT_DIR` outranks `PI_CODING_AGENT_DIR` (`resources::agent_dir`) and `TYPO_OFFLINE` is
# honoured beside `PI_OFFLINE` (`resources::offline`), so both are dropped rather than pinned.
# Names are matched by shape, not listed: thirty key-shaped variables exist today. Tracked in #140.
def _inherited():
    return {k: v for k, v in os.environ.items()
            if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                "_CREDENTIALS", "_BASE_URL"))
                    or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                     "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                    or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))}

RELEVANT = {
    "reload-resources",
    "user-prompt",
    "project-prompt",
    "package-prompt",
    "skill:user-skill",
    "skill:project-skill",
    "skill:package-skill",
    "skill:late-user",
    "skill:late-package",
}


def environment(root):
    env = dict(
        _inherited(),
        HOME=str(root),
        PI_CODING_AGENT_DIR=str(root / "agent"),
        PI_OFFLINE="1",
        PI_SKIP_VERSION_CHECK="1",
    )
    env.pop("PI_CODING_AGENT_SESSION_DIR", None)
    env.pop("PI_PACKAGE_DIR", None)
    return env


def write(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)


def skill(description):
    return f"---\nname: {{name}}\ndescription: {description}\n---\nContent"


def prompt(description):
    return f"---\ndescription: {description}\n---\nPrompt"


def setup_reload(root):
    agent = root / "agent"
    project = root / "project"
    package = agent / "pkgs" / "fixture"
    write(
        agent / "extensions" / "reload-resources.ts",
        """export default function(pi) {
  pi.registerCommand("reload-resources", {
    description: "reload resources",
    handler: async (_args, ctx) => { await ctx.reload(); },
  });
}
""",
    )
    write(
        agent / "skills" / "user-skill" / "SKILL.md",
        skill("user-v1").replace("{name}", "user-skill"),
    )
    write(agent / "prompts" / "user-prompt.md", prompt("user prompt"))
    write(
        project / ".pi" / "skills" / "project-skill" / "SKILL.md",
        skill("project skill").replace("{name}", "project-skill"),
    )
    write(project / ".pi" / "prompts" / "project-prompt.md", prompt("project prompt"))
    write(
        package / "package.json",
        json.dumps({"name": "fixture-package", "pi": {"skills": ["skills"], "prompts": ["prompts"]}}),
    )
    write(
        package / "skills" / "package-skill" / "SKILL.md",
        skill("package skill").replace("{name}", "package-skill"),
    )
    write(package / "prompts" / "package-prompt.md", prompt("package prompt"))
    write(agent / "settings.json", json.dumps({"packages": ["pkgs/fixture"]}))
    return agent, project, package


def relative(root, value):
    if not value:
        return value
    try:
        return str(Path(value).resolve().relative_to(root.resolve())).replace(os.sep, "/")
    except (OSError, ValueError):
        return value


def view(item, root):
    info = item.get("sourceInfo") or {}
    return {
        "name": item.get("name"),
        "description": item.get("description"),
        "source": item.get("source"),
        "path": relative(root, info.get("path")),
        "sourceInfo": {
            "source": info.get("source"),
            "scope": info.get("scope"),
            "origin": info.get("origin"),
            "baseDir": relative(root, info.get("baseDir")),
        },
    }


class Rpc:
    def __init__(self, binary, root, project, extra=()):
        self.root = root
        self.stderr = tempfile.TemporaryFile(mode="w+")
        self.process = subprocess.Popen(
            [str(binary), "--mode", "rpc", "--no-session", "--approve", *extra],
            cwd=project,
            env=environment(root),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=self.stderr,
            text=True,
            start_new_session=True,
        )
        self.sequence = 0

    def request(self, payload):
        self.sequence += 1
        request = dict(payload, id=f"request-{self.sequence}")
        assert self.process.stdin is not None
        self.process.stdin.write(json.dumps(request) + "\n")
        self.process.stdin.flush()
        assert self.process.stdout is not None
        while True:
            line = self.process.stdout.readline()
            if not line:
                self.stderr.seek(0)
                raise AssertionError(
                    f"{self.process.args[0]} exited while waiting for {payload}: {self.stderr.read()}"
                )
            try:
                record = json.loads(line)
            except json.JSONDecodeError:
                continue
            if record.get("type") == "response" and record.get("id") == request["id"]:
                if not record.get("success"):
                    raise AssertionError(f"{self.process.args[0]} rejected {payload}: {record}")
                return record

    def commands(self):
        record = self.request({"type": "get_commands"})
        return {
            item["name"]: view(item, self.root)
            for item in record["data"]["commands"]
            if item.get("name") in RELEVANT
        }

    def reload(self):
        record = self.request({"type": "prompt", "message": "/reload-resources"})
        assert record.get("data", {}).get("disposition") == "handled", record

    def close(self):
        if self.process.stdin is not None:
            self.process.stdin.close()
        try:
            self.process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.process.terminate()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()
        self.stderr.seek(0)
        return self.stderr.read()


def mark(name, commands, expected, description=None):
    if name in expected:
        assert name in commands, f"{name} missing from {sorted(commands)}"
        if description is not None:
            assert commands[name]["description"] == description, commands[name]
    else:
        assert name not in commands, f"{name} unexpectedly present: {commands[name]}"


def reload_scenario(binary):
    root = Path(tempfile.mkdtemp(prefix="resource-reload-")).resolve()
    agent, project, package = setup_reload(root)
    rpc = Rpc(binary, root, project)
    try:
        initial = rpc.commands()
        for name in (
            "reload-resources",
            "user-prompt",
            "project-prompt",
            "package-prompt",
            "skill:user-skill",
            "skill:project-skill",
            "skill:package-skill",
        ):
            mark(name, initial, RELEVANT)
        assert initial["skill:user-skill"]["description"] == "user-v1"
        assert initial["skill:user-skill"]["sourceInfo"]["scope"] == "user"
        assert initial["skill:project-skill"]["sourceInfo"]["scope"] == "project"
        assert initial["skill:package-skill"]["sourceInfo"]["origin"] == "package"

        write(
            agent / "skills" / "late-user" / "SKILL.md",
            skill("late user").replace("{name}", "late-user"),
        )
        write(
            package / "skills" / "late-package" / "SKILL.md",
            skill("late package").replace("{name}", "late-package"),
        )
        write(
            agent / "skills" / "user-skill" / "SKILL.md",
            skill("user-v2").replace("{name}", "user-skill"),
        )
        (project / ".pi" / "prompts" / "project-prompt.md").unlink()
        rpc.reload()
        first = rpc.commands()
        mark("skill:late-user", first, RELEVANT)
        mark("skill:late-package", first, RELEVANT)
        mark("project-prompt", first, set())
        assert first["skill:user-skill"]["description"] == "user-v2"
        assert first["skill:project-skill"]["description"] == "project skill"
        assert first["skill:package-skill"]["description"] == "package skill"

        write(agent / "settings.json", json.dumps({"packages": []}))
        rpc.reload()
        second = rpc.commands()
        for name in ("skill:package-skill", "skill:late-package", "package-prompt"):
            mark(name, second, set())
        mark("skill:user-skill", second, RELEVANT)
        mark("skill:project-skill", second, RELEVANT)

        write(agent / "settings.json", json.dumps({"packages": ["pkgs/fixture"]}))
        rpc.reload()
        third = rpc.commands()
        mark("skill:package-skill", third, RELEVANT)
        mark("skill:late-package", third, RELEVANT)
        mark("package-prompt", third, RELEVANT)
        mark("skill:user-skill", third, RELEVANT)
        return {"initial": initial, "first": first, "second": second, "third": third}
    finally:
        stderr = rpc.close()
        if "Error" in stderr:
            raise AssertionError(f"{binary} reported an error during reload: {stderr}")
        shutil.rmtree(root, ignore_errors=True)


def one_shot(binary, root, extra, settings=None, project_settings=None, extension=None):
    agent = root / "agent"
    project = root / "project"
    project.mkdir(parents=True, exist_ok=True)
    write(agent / "settings.json", json.dumps(settings or {}))
    if project_settings is not None:
        write(project / ".pi" / "settings.json", json.dumps(project_settings))
    if extension is not None:
        write(agent / "extensions" / "other-mcp.ts", extension)
    proc = subprocess.run(
        [str(binary), "--mode", "rpc", "--no-session", "--approve", *extra],
        cwd=project,
        env=environment(root),
        input='{"type":"get_commands","id":"command"}\n',
        text=True,
        capture_output=True,
        timeout=35,
    )
    commands = {}
    for line in proc.stdout.splitlines():
        try:
            record = json.loads(line)
        except json.JSONDecodeError:
            continue
        if record.get("command") == "get_commands" and record.get("success"):
            commands = {
                item["name"]: view(item, root)
                for item in record["data"]["commands"]
                if item.get("name") in {"llama", "mcp"}
            }
    return proc, commands


def names(commands):
    return sorted(commands)


def builtin_checks(binary):
    observations = {}
    cases = [
        ("default", [], {"llama", "mcp"}),
        ("disabled", [], {"llama"}, {"extensions": ["-builtin:mcp"]}),
        (
            "project-override",
            [],
            {"mcp"},
            {"extensions": ["-builtin:mcp"]},
            {"extensions": ["+builtin:mcp", "-builtin:llama.cpp"]},
        ),
        ("no-extensions", ["-ne"], set()),
        ("explicit", ["-ne", "-e", "builtin:llama.cpp"], {"llama"}),
    ]
    for case in cases:
        label, extra, expected, *settings = case
        root = Path(tempfile.mkdtemp(prefix=f"resource-{label}-")).resolve()
        try:
            user_settings = settings[0] if settings else None
            project_settings = settings[1] if len(settings) > 1 else None
            proc, commands = one_shot(binary, root, extra, user_settings, project_settings)
            assert proc.returncode == 0, (binary, label, proc.stdout, proc.stderr)
            assert set(commands) == expected, (binary, label, commands, proc.stderr)
            observations[label] = commands
        finally:
            shutil.rmtree(root, ignore_errors=True)

    # The unknown built-in name is rejected before any session starts.
    root = Path(tempfile.mkdtemp(prefix="resource-unknown-")).resolve()
    try:
        proc, _ = one_shot(
            binary,
            root,
            ["-ne", "-e", "builtin:missing"],
        )
        assert proc.returncode == 1, (binary, proc.returncode, proc.stdout, proc.stderr)
        assert "Unknown built-in extension: builtin:missing" in proc.stderr, proc.stderr
    finally:
        shutil.rmtree(root, ignore_errors=True)

    # A third-party /mcp command replaces the built-in command.
    root = Path(tempfile.mkdtemp(prefix="resource-replace-")).resolve()
    try:
        proc, commands = one_shot(
            binary,
            root,
            [],
            extension="""export default function(pi) {
  pi.registerCommand("mcp", { description: "other mcp", handler: async () => {} });
}
""",
        )
        assert proc.returncode == 0, (binary, proc.stdout, proc.stderr)
        assert set(commands) == {"llama", "mcp"}, commands
        assert commands["mcp"]["description"] == "other mcp", commands
        assert "registers command `/mcp`" in proc.stderr, proc.stderr
        observations["replacement"] = commands
    finally:
        shutil.rmtree(root, ignore_errors=True)

    # An unparsable package manifest aborts startup in both implementations,
    # although the concrete error type/message differs.
    root = Path(tempfile.mkdtemp(prefix="resource-invalid-")).resolve()
    try:
        package = root / "invalid"
        write(package / "package.json", "{")
        write(package / "extensions" / "x.ts", "export default function() {}")
        proc, _ = one_shot(binary, root, [], {"packages": [str(package)]})
        assert proc.returncode != 0, (binary, proc.returncode, proc.stdout, proc.stderr)
        observations["invalid-manifest"] = proc.returncode != 0
    finally:
        shutil.rmtree(root, ignore_errors=True)
    return observations


def main():
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    pi, rust = (Path(argument).resolve() for argument in sys.argv[1:])
    official_reload = reload_scenario(pi)
    rust_reload = reload_scenario(rust)
    assert official_reload == rust_reload, "reload observations differ"
    official_builtins = builtin_checks(pi)
    rust_builtins = builtin_checks(rust)
    assert official_builtins == rust_builtins, "built-in observations differ"
    print("resource-loader reload and built-in checks passed")


if __name__ == "__main__":
    main()
