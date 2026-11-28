#!/usr/bin/env python3
"""Skills parity: Pi 1.0.0 vs Rust port.

Usage: python3 tests/reference/skills-parity.py /path/to/pi /path/to/pi-port

Runs isolated user/project/explicit skill trees in RPC and print modes. The
RPC probe compares discovered commands and sourceInfo provenance. The print
probe uses a loopback provider plus an extension hook to compare the generated
skills prompt section and /skill: expansion in the provider payload.
"""
import json
import os
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


EXTENSION = r'''
import {writeFileSync} from "node:fs";
export default pi => {
    pi.on("before_agent_start", event => {
        writeFileSync("hook.json", JSON.stringify({
            systemPrompt: event.systemPrompt,
            prompt: event.prompt
        }));
    });
};
'''


def skill(directory, name, description, extra=""):
    directory.mkdir(parents=True)
    (directory / "SKILL.md").write_text(
        f"---\nname: {name}\ndescription: {description}\n{extra}---\nBody for {name}.\n"
    )


def setup(root):
    work = root / "work"
    agent = root / "agent"
    work.mkdir()
    agent.mkdir()
    skills = agent / "skills"
    skill(skills / "visible", "visible", "Visible & <demo>")
    skill(skills / "manual", "manual", "Manual only", "disable-model-invocation: true\n")
    skill(skills / "invalid", "Bad_Name", "Invalid name but usable")
    skill(skills / "dup", "same", "User collision")
    skill(skills / "project-dup", "project-same", "Project duplicate")
    skill(work / ".pi" / "skills" / "dup", "same", "Project collision")
    skill(work / ".pi" / "skills" / "project", "project", "Project skill")
    skill(root / "extra" / "explicit", "explicit", "Explicit skill")
    # Root plain markdown loads; nested plain markdown does not in Pi mode.
    (skills / "top.md").write_text(
        "---\nname: top\ndescription: Root markdown\n---\nRoot body.\n"
    )
    (skills / "nested").mkdir()
    (skills / "nested" / "deep.md").write_text(
        "---\nname: deep\ndescription: Nested markdown\n---\nNested body.\n"
    )
    # Ignore rules from the skills root hide the whole subtree.
    (skills / "ignored").mkdir()
    (skills / "ignored" / "SKILL.md").write_text(
        "---\nname: ignored\ndescription: Ignored\n---\nIgnored body.\n"
    )
    (skills / ".gitignore").write_text("ignored/\n")
    (work / "hook.mjs").write_text(EXTENSION)
    return work, agent


def environment(root, agent):
    env = {key: os.environ[key] for key in ("PATH", "TMPDIR", "LANG") if key in os.environ}
    env.update(
        HOME=str(root),
        PI_CODING_AGENT_DIR=str(agent),
        PI_OFFLINE="1",
        PI_SKIP_VERSION_CHECK="1",
    )
    return env


def normalize(value, root):
    if isinstance(value, str):
        for prefix in (str(root.resolve()), str(root)):
            value = value.replace(prefix, "<root>")
        return value
    if isinstance(value, list):
        return [normalize(item, root) for item in value]
    if isinstance(value, dict):
        return {key: normalize(item, root) for key, item in value.items()}
    return value


def rpc_commands(binary, root, work, env, explicit):
    ignored = root / "agent" / "skills" / "ignored"
    proc = subprocess.run(
        [
            str(binary),
            "--mode",
            "rpc",
            "--no-session",
            "--approve",
            "--skill",
            str(explicit),
            "--skill",
            str(ignored),
        ],
        cwd=work,
        env=env,
        input='{"type":"get_commands"}\n',
        text=True,
        capture_output=True,
        timeout=40,
    )
    assert proc.returncode == 0, (binary, proc.stdout, proc.stderr)
    commands = {}
    for line in proc.stdout.splitlines():
        try:
            record = json.loads(line)
        except json.JSONDecodeError:
            continue
        if record.get("command") == "get_commands" and record.get("success"):
            for item in record["data"]["commands"]:
                if item.get("source") == "skill":
                    commands[item["name"]] = normalize(
                        {
                            "description": item.get("description"),
                            "sourceInfo": item.get("sourceInfo"),
                        },
                        root,
                    )
    return commands


def print_probe(binary, root, work, agent, env, payloads, prompt, extra=()):
    before = len(payloads)
    proc = subprocess.run(
        [
            str(binary),
            "--no-session",
            "-p",
            "--approve",
            "--provider",
            "fixture",
            "--model",
            "fixture",
            "-e",
            "./hook.mjs",
            *extra,
            prompt,
        ],
        cwd=work,
        env=env,
        capture_output=True,
        text=True,
        timeout=40,
    )
    assert proc.returncode == 0, (binary, proc.stdout, proc.stderr)
    assert len(payloads) == before + 1, payloads[before:]
    hook = json.loads((work / "hook.json").read_text())
    payload = payloads[-1]
    user = [
        message.get("content")
        for message in payload.get("messages", [])
        if message.get("role") == "user"
    ][-1]
    if not isinstance(user, str):
        user = "".join(
            part.get("text", "")
            for part in user
            if isinstance(part, dict) and part.get("type") == "text"
        )
    system = hook.get("systemPrompt") or ""
    start = system.find("<skills>")
    end = system.find("</skills>", start)
    section = None if start < 0 or end < 0 else system[start : end + len("</skills>")]
    return normalize(section, root), normalize(user, root)


def probe(binary):
    payloads = []

    class Provider(BaseHTTPRequestHandler):
        def do_POST(self):
            payloads.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
            data = b'data: {"choices":[{"index":0,"delta":{"content":"ok"},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n'
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def log_message(self, *_):
            pass

    with tempfile.TemporaryDirectory() as location, ThreadingHTTPServer(
        ("127.0.0.1", 0), Provider
    ) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            root = Path(location).resolve()
            work, agent = setup(root)
            (agent / "models.json").write_text(
                json.dumps(
                    {
                        "providers": {
                            "fixture": {
                                "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
                                "api": "openai-completions",
                                "apiKey": "fixture",
                                "models": [{"id": "fixture", "name": "Fixture"}],
                            }
                        }
                    }
                )
            )
            env = environment(root, agent)
            commands = rpc_commands(binary, root, work, env, root / "extra" / "explicit")
            tilde_commands = rpc_commands(binary, root, work, env, "~/extra/explicit")
            assert "skill:explicit" in tilde_commands and tilde_commands == commands, (
                binary, tilde_commands, commands
            )
            visible, invoked = print_probe(
                binary,
                root,
                work,
                agent,
                env,
                payloads,
                "/skill:visible target",
                ("--skill", str(root / "extra" / "explicit")),
            )
            _, hidden = print_probe(
                binary,
                root,
                work,
                agent,
                env,
                payloads,
                "/skill:manual target",
            )
            _, unknown = print_probe(
                binary,
                root,
                work,
                agent,
                env,
                payloads,
                "/skill:missing target",
            )
        finally:
            server.shutdown()
            thread.join()
    return {
        "commands": commands,
        "visible": visible,
        "invoked": invoked,
        "hidden": hidden,
        "unknown": unknown,
    }


def main():
    if len(sys.argv) not in (2, 3):
        raise SystemExit(__doc__)
    reference = probe(Path(sys.argv[1]).resolve())

    expected = {
        "skill:visible",
        "skill:manual",
        "skill:Bad_Name",
        "skill:same",
        "skill:project",
        "skill:project-same",
        "skill:top",
        "skill:explicit",
        "skill:ignored",
    }
    assert set(reference["commands"]) == expected, reference["commands"]
    assert "skill:deep" not in reference["commands"]
    assert reference["commands"]["skill:ignored"]["sourceInfo"]["source"] == "local"
    assert reference["commands"]["skill:ignored"]["sourceInfo"]["scope"] == "user"
    assert reference["commands"]["skill:same"]["description"] == "Project collision"
    assert reference["commands"]["skill:visible"]["sourceInfo"]["scope"] == "user"
    assert reference["commands"]["skill:project"]["sourceInfo"]["scope"] == "project"
    assert reference["commands"]["skill:explicit"]["sourceInfo"]["scope"] == "temporary"
    assert reference["visible"] and "manual" not in reference["visible"]
    assert reference["visible"].count("<name>") == 7, reference["visible"]
    assert reference["invoked"].startswith(
        '<skill name="visible" location="<root>/agent/skills/visible/SKILL.md">'
    ), reference["invoked"]
    assert reference["invoked"].endswith("\n\nBody for visible.\n</skill>\n\ntarget"), reference["invoked"]
    assert reference["hidden"].startswith(
        '<skill name="manual" location="<root>/agent/skills/manual/SKILL.md">'
    ), reference["hidden"]
    assert reference["unknown"] == "/skill:missing target"

    if len(sys.argv) == 2:
        return
    actual = probe(Path(sys.argv[2]).resolve())
    for field in ("commands", "visible", "invoked", "hidden", "unknown"):
        assert actual[field] == reference[field], (
            field,
            reference[field],
            actual[field],
        )
    print("Pi and Rust match on skill discovery, provenance, prompt section and /skill expansion.")


if __name__ == "__main__":
    main()
