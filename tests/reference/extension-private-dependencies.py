#!/usr/bin/env python3
"""Check private package resolution and tool ownership through the two public CLIs."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile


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


EXTENSION = """import name from "fixture-private-name";
import {writeFileSync} from "node:fs";
export default pi => {
    pi.registerTool({name, label:name, description:name, parameters:{type:"object",properties:{}},
        execute: async () => ({content:[{type:"text",text:name}]})});
    pi.on("session_start", () => {
        const tools = pi.getAllTools().filter(tool => tool.name.startsWith("fixture_private_"));
        writeFileSync(process.env.FIXTURE_RESULT, JSON.stringify(Object.fromEntries(
            tools.map(tool => [tool.name, tool.sourceInfo.path])
        )));
    });
};
"""


def probe(binary, root):
    agent = root / "agent"
    expected = {}
    for name in ("left", "right"):
        package = agent / "extensions" / name
        dependency = package / "node_modules" / "fixture-private-name"
        dependency.mkdir(parents=True)
        (dependency / "package.json").write_text(json.dumps({
            "name": "fixture-private-name", "type": "module", "exports": "./index.js"
        }))
        tool = "fixture_private_" + name
        (dependency / "index.js").write_text(f"export default {json.dumps(tool)};\n")
        entry = package / "index.ts"
        entry.write_text(EXTENSION)
        expected[tool] = str(entry)
    snapshot = root / "observed.json"
    env = dict(_inherited(), HOME=str(root), PI_CODING_AGENT_DIR=str(agent), FIXTURE_RESULT=str(snapshot))
    result = subprocess.run([binary, "--offline", "--mode", "rpc", "--no-session"],
                            input='{"type":"get_state","id":"ready"}\n', cwd=root, env=env,
                            capture_output=True, text=True, timeout=30)
    result.check_returncode()
    frames = [json.loads(line) for line in result.stdout.splitlines() if line]
    if not any(frame.get("id") == "ready" and frame.get("success") for frame in frames):
        raise RuntimeError(f"{binary}: missing startup acknowledgment: {result.stderr}")
    observed = json.loads(snapshot.read_text()) if snapshot.exists() else None
    if observed != expected:
        raise AssertionError(f"{binary}: expected {expected}, got {observed}; stderr={result.stderr}")

    invalid = root / "invalid.ts"
    for content, detail in [
        ("export const value = true;", f"Extension does not export a valid factory function: {invalid}"),
        ('export default () => { throw Error("fixture rejected"); };', "Failed to load extension: fixture rejected"),
    ]:
        invalid.write_text(content)
        result = subprocess.run([binary, "--offline", "--mode", "rpc", "--no-session", "-ne", "-e", str(invalid)],
                                input="", cwd=root, env=env, capture_output=True, text=True, timeout=30)
        diagnostic = f'Error: Failed to load extension "{invalid}": {detail}'
        if diagnostic not in result.stderr.splitlines():
            raise AssertionError(f"{binary}: missing {diagnostic!r} in {result.stderr!r}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pi", type=Path)
    parser.add_argument("rust", type=Path)
    args = parser.parse_args()
    for binary in (args.pi, args.rust):
        with tempfile.TemporaryDirectory() as root:
            probe(binary.resolve(strict=True), Path(root).resolve())
        print(f"{binary}: private packages, tool source paths, and factory diagnostics matched", flush=True)


if __name__ == "__main__":
    main()
