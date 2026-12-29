"""Compare shell tool definitions and local shell operations in both public extension hosts."""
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

EXTENSION = r"""
import { writeFileSync } from "node:fs";
import { join, delimiter } from "node:path";
import {
  createBashToolDefinition, createPowerShellToolDefinition,
  createBashTool, createPowerShellTool, createLocalBashOperations, createLocalPowerShellOperations
} from "@earendil-works/pi-coding-agent";

export default function (pi) {
  pi.on("session_start", async () => {
    const cwd = process.cwd();
    const report = {};
    const metadata = t => ({
      name: t.name, label: t.label, description: t.description, parameters: t.parameters,
      outputSchema: t.outputSchema, constrainedSampling: t.constrainedSampling,
      promptSnippet: t.promptSnippet, promptGuidelines: t.promptGuidelines
    });
    for (const factory of [createBashTool, createBashToolDefinition, createPowerShellTool, createPowerShellToolDefinition]) {
      const options = {operations: {exec: async (command, dir, {onData, env}) => {
        report.spawn = {command, usesContextCwd: dir === join(cwd, "other"), firstPathIsAgentBin:
          env.PATH.split(delimiter)[0] === join(process.env.PI_CODING_AGENT_DIR, "bin")};
        onData(Buffer.from("ok")); return {exitCode: 0};
      }}, exposeSessionEnvironment: false};
      const tool = factory(cwd, options);
      const key = tool.name + (tool.renderCall ? "Definition" : "Tool");
      report[key] = metadata(tool);
      const result = await tool.execute("test", {command: "example"}, undefined, undefined, {cwd: join(cwd, "other")});
      report[key + "Exec"] = {...report.spawn, text: result.content[0].text};
    }
    delete report.spawn;
    async function exec(ops, command) {
      const chunks = [];
      try {
        const {exitCode} = await ops.exec(command, cwd, {onData: b => chunks.push(b)});
        return {output: Buffer.concat(chunks).toString(), exitCode};
      } catch(e) { return {error: e.message}; }
    }
    const shell = createLocalBashOperations();
    report.defaultBash = await exec(shell, "test -n \"$BASH_VERSION\" && printf bash");
    report.missingShell = await exec(createLocalBashOperations({shellPath: join(cwd, "missing")}), "ignored");
    report.missingShell.error = report.missingShell.error.replace(cwd, "<cwd>");
    const override = createBashTool(cwd, {
      shellPath: join(cwd, "missing"),
      operations: {exec: async () => ({exitCode: 0})}
    });
    report.operationsOverride = (await override.execute("test", {command: "ignored"})).structuredContent.exit_code;
    if (process.platform !== "win32") {
      const broken = join(cwd, "broken-shell");
      writeFileSync(broken, "#!/no-such-interpreter-for-pi-shell-test\n", {mode: 0o700});
      const failure = await exec(createLocalBashOperations({shellPath: broken}), "ignored");
      report.spawnFailure = failure.error?.includes("ENOENT");
      const wsl = String.raw`C:\Windows\System32\bash.exe`;
      writeFileSync(join(cwd, wsl), '#!/bin/sh\ntest "$#" = 1 && test "$1" = -s || exit 42\ncat\n', {mode: 0o700});
      const savedPath = process.env.PATH;
      process.env.PATH = cwd + delimiter + savedPath;
      try {
        const command = 'name="world"; count=3; echo "${name} ${count}";\n';
        const result = await exec(createLocalBashOperations({shellPath: wsl}), command);
        report.wslStdin = result.exitCode === 0 && result.output === command;
      } finally { process.env.PATH = savedPath; }
    }
    report.quietPipe = await exec(shell, "(sleep 2; printf too-late) & printf foreground");
    if (process.platform !== "win32") {
      const script = "import os,time;os.write(1,b'a');pid=os.fork();pid and os._exit(0);" +
        "[(os.write(1,b'x'),time.sleep(.01)) for _ in range(30)]";
      report.activePipe = await exec(shell, "exec python3 -c " + JSON.stringify(script));
    }
    if (process.platform !== "win32") report.powerShellError = await exec(createLocalPowerShellOperations(), "ignored");
    writeFileSync(process.env.SHELL_FACTORY_REPORT, JSON.stringify(report));
  });
}
"""


def capture(binary):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        ext = root / "probe.mjs"
        ext.write_text(EXTENSION)
        result = root / "result.json"
        env = dict(_inherited(), HOME=tmp, USERPROFILE=tmp, PI_CODING_AGENT_DIR=str(root / "agent"),
                   SHELL="/bin/false", PI_OFFLINE="1", SHELL_FACTORY_REPORT=str(result))
        subprocess.run([binary, "--mode", "rpc", "--offline", "--no-session", "--no-tools",
                        "--no-extensions", "--no-skills", "--no-themes", "-e", ext],
                       input="", text=True, cwd=tmp, env=env, capture_output=True, timeout=30, check=True)
        return json.loads(result.read_text())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pi", type=Path)
    parser.add_argument("rust", type=Path)
    args = parser.parse_args()
    pi = capture(args.pi.resolve())
    rust = capture(args.rust.resolve())
    assert pi["quietPipe"] == {"output": "foreground", "exitCode": 0}, pi
    if os.name != "nt":
        assert pi["activePipe"]["output"] == "a" + "x" * 30, pi
    assert pi["defaultBash"] == {"output": "bash", "exitCode": 0}, pi
    assert pi["operationsOverride"] == 0, pi
    if os.name != "nt":
        assert pi["spawnFailure"] and pi["wslStdin"], pi
    for shell in ("bash", "powershell"):
        for kind in ("Definition", "Tool"):
            item = pi[shell + kind]
            assert item["outputSchema"]["type"] == "object" and item["constrainedSampling"]["strict"] == "prefer", item
            assert pi[shell + kind + "Exec"] == {"command": "example", "usesContextCwd": True, "firstPathIsAgentBin": True, "text": "ok"}
    for key in pi.keys() | rust.keys():
        assert pi.get(key) == rust.get(key), (key, pi.get(key), rust.get(key))
    print(f"{len(pi)} shell SDK observations matched")
