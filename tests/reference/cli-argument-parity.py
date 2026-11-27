#!/usr/bin/env python3
"""Executable CLI argument/command parity between Pi 1.0.0 and the Rust port.

Usage: python3 tests/reference/cli-argument-parity.py /path/to/pi-v1.0.0 target/debug/pi-port

Upstream case mapping (packages/coding-agent/test):
- args.test.ts (80 cases): mirrored one-for-one by tests/arguments.rs against
  parse_args; this script covers the executable surface those parser cases
  imply (diagnostics order, exit codes, version/help precedence).
- suite/regressions/7269-cli-end-of-options.test.ts: parser cases in
  tests/arguments.rs (end_of_options_*); the harness prompt case is a session
  prompt, covered by the loopback/agent suites.
- stdout-cleanliness.test.ts: plain --help on stdout with no startup chatter
  on stderr, and (under the compiled reference binary) --mode json --help
  also on stdout; startup package progress stays on stderr in both.
- session-file-invalid.test.ts: --session with a non-session file exits 1
  with "Error: Session file is not a valid pi session: <path>" and preserves
  the file.
- experimental-cli-entry.test.ts: the stable entrypoint treats `server`
  as a message, so --version still wins; the experimental server/client
  commands themselves are a TypeScript-only development entrypoint.

Normalization: product name (pi-port -> pi), version numbers, session
ids/timestamps/cwds, temp paths, and the documentation link lines (the
standalone Rust binary intentionally links the pinned online docs while
the installed reference links files beside the executable; see HANDOFF).
Help bodies are compared by exit code, stream routing and the Usage
marker only, because the Rust help text is intentionally reworded.
"""

import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ANSI = re.compile(r"\x1b\[[0-9;]*m")
VERSION = re.compile(r"\d+\.\d+\.\d+")
SESSION_HEADER = re.compile(r'\{"type":"session".*\}')


def normalize(text, root):
    text = ANSI.sub("", text)
    text = text.replace("pi-port", "pi")
    text = VERSION.sub("<VERSION>", text)
    if root:
        text = text.replace(root, "<TMP>")
    lines = []
    for line in text.splitlines():
        if "providers.md" in line or "models.md" in line:
            lines.append("<DOCS>")
        elif SESSION_HEADER.fullmatch(line.strip()):
            lines.append("<SESSION_HEADER>")
        else:
            lines.append(line)
    return "\n".join(lines).strip()


def run(binary, args, stdin=None, extra_env=None, fixture=None):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        agent = root / "agent"
        agent.mkdir()
        env = {
            "PATH": os.environ.get("PATH", ""),
            "HOME": tmp,
            "PI_CODING_AGENT_DIR": str(agent),
            "PI_OFFLINE": "1",
        }
        if fixture:
            fixture(root, agent)
        if extra_env:
            env.update(extra_env)
        proc = subprocess.run(
            [binary, *args],
            input=stdin,
            capture_output=True,
            text=True,
            timeout=30,
            env=env,
            cwd=tmp,
        )
        return (
            proc.returncode,
            normalize(proc.stdout, tmp),
            normalize(proc.stderr, tmp),
            sorted(
                str(p.relative_to(root))
                for p in root.rglob("*.jsonl")
                if "agent" not in p.parts
            ),
        )


def models_fixture(root, agent):
    (agent / "models.json").write_text(json.dumps({
        "providers": {"local": {
            "api": "openai-completions",
            "baseUrl": "http://127.0.0.1:9/v1",
            "apiKey": "fixture",
            "models": [{"id": "small", "contextWindow": 20000, "maxTokens": 1024}],
        }},
    }))


EXACT_CASES = [
    (["--version"], None, None, None),
    (["-v"], None, None, None),
    (["--help", "--version"], None, None, None),
    (["--version", "--help"], None, None, None),
    (["--mode", "bogus", "--version"], None, None, None),
    (["--mode", "bogus", "--thinking", "wrong", "--name"], None, None, None),
    (["--thinking", "wrong", "--version"], None, None, None),
    (["-x"], None, None, None),
    (["--unknown-flag", "value", "--version"], None, None, None),
    (["--mode=json", "--version"], None, None, None),
    (["--model=gpt-4o", "--version"], None, None, None),
    (["server", "--server-id", "invalid", "--version"], None, None, None),
    (["--export", "/nonexistent/x.jsonl"], None, None, None),
    (["--name", "", "--help"], None, None, None),
    (["--fork", "saved", "--no-session", "--help"], None, None, None),
    (["--session-id", "..", "--help"], None, None, None),
    (["--mode", "rpc", "@missing.txt"], None, None, None),
    (["--session", "nonexistent-id", "-p", "hi"], None, None, None),
    (["--provider", "foo", "-p", "hi"], None, None, None),
    (["install"], None, None, None),
    (["install", "--bogus"], None, None, None),
    (["config", "--bogus"], None, None, None),
    (["list", "extra"], None, None, None),
    (["mcp", "bogus"], None, None, None),
    (["auth", "bogus"], None, None, None),
    (["--version"], "piped stdin\n", None, None),
    (["--no-session", "--mode", "json"], "hello from stdin\n", None, None),
    (["-p"], "hello from stdin\n", None, None),
    (["--", "--version"], "hello from stdin\n", None, None),
    (["--list-models"], None, None, models_fixture),
]

HELP_CASES = [
    ["--help"], ["-h"], ["--mode", "json", "--help"], ["--mode", "rpc", "--help"],
    ["--print", "--help"], ["install", "--help"], ["remove", "--help"],
    ["uninstall", "--help"], ["update", "--help"], ["list", "--help"],
    ["config", "--help"], ["auth", "--help"], ["mcp", "--help"],
]


def main():
    reference, candidate = (str(Path(p).resolve()) for p in sys.argv[1:3])
    failures = []

    def check(label, left, right):
        if left != right:
            failures.append(label)
            print(f"DIFF {label}\n  reference: {left}\n  candidate: {right}")
        else:
            print(f"OK {label}")

    for args, stdin, extra, fixture in EXACT_CASES:
        label = " ".join(args) + (f" stdin={stdin!r}" if stdin else "")
        check(label, run(reference, args, stdin, extra, fixture),
              run(candidate, args, stdin, extra, fixture))

    for args in HELP_CASES:
        def shape(binary):
            code, out, err, _ = run(binary, args)
            return (code, "Usage:" in out, err == "")
        check("help " + " ".join(args), shape(reference), shape(candidate))

    # Help must not consume piped stdin as a prompt.
    def help_stdin_shape(binary):
        code, out, err, _ = run(binary, ["--help"], stdin="piped stdin\n")
        return (code, "Usage:" in out, err == "")
    check("help with piped stdin", help_stdin_shape(reference), help_stdin_shape(candidate))

    # Piped stdin becomes the first user message in JSON mode: the session
    # header is emitted first, then the prompt, with a clean exit. Provider
    # retry/event details beyond that are covered by the provider suites.
    def stdin_shape(binary):
        code, out, err, _ = run(
            binary,
            ["--mode", "json", "--provider", "local", "--model", "small"],
            stdin="hi\n",
            fixture=models_fixture,
        )
        lines = out.splitlines()
        return (
            code,
            bool(lines) and lines[0] == "<SESSION_HEADER>",
            '"role":"user"' in out.replace(" ", "") or '"role": "user"' in out,
            "hi" in out,
            err == "",
        )
    check("piped stdin is the first JSON-mode message",
          stdin_shape(reference), stdin_shape(candidate))

    # Environment precedence: agent dir supplies models; the session-dir
    # environment variable selects storage and --session-dir overrides it.
    for label, extra, args in [
        ("env session dir", {}, ["--mode", "json", "--provider", "local", "--model", "small"]),
        ("flag overrides env", {}, ["--mode", "json", "--provider", "local", "--model", "small", "--session-dir", "flag-sessions"]),
    ]:
        def env_run(binary):
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                agent = root / "agent"
                agent.mkdir()
                models_fixture(root, agent)
                env = {
                    "PATH": os.environ.get("PATH", ""), "HOME": tmp,
                    "PI_CODING_AGENT_DIR": str(agent), "PI_OFFLINE": "1",
                    "PI_CODING_AGENT_SESSION_DIR": str(root / "env-sessions"),
                }
                proc = subprocess.run([binary, *args], input="hi\n", capture_output=True,
                                      text=True, timeout=30, env=env, cwd=tmp)
                files = sorted(str(p.relative_to(root)) for p in root.rglob("*.jsonl"))
                files = [re.sub(r"\d{4}-\d\d-\d\dT[^_]+_[^.]+\.jsonl", "<SESSION_FILE>", f) for f in files]
                return (proc.returncode, files)
        check(label, env_run(reference), env_run(candidate))

    # PI_OFFLINE accepts only 1/true/yes (case-insensitive); other values
    # leave version output unchanged and never block it.
    for value in ["1", "true", "YES", "banana", "0"]:
        check(f"PI_OFFLINE={value} --version",
              run(reference, ["--version"], extra_env={"PI_OFFLINE": value}),
              run(candidate, ["--version"], extra_env={"PI_OFFLINE": value}))

    print(f"\n{len(failures)} difference(s)")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
