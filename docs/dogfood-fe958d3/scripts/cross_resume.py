#!/usr/bin/env python3
"""Sessions written by one binary and resumed by the other.

    cross_resume.py PI RUST [scenario ...]

A scenario runs one or more steps against the mock to build a saved session,
then a final prompt. Every writer/reader pair runs in an identical fresh layout:
Pi->Pi is the reference. For each pair the request the reader sends (without the
system prompt) and its exit status must equal the reference. The shape of the
session each binary writes is compared as well.
"""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "fixtures"))
sys.dont_write_bytecode = True
import mock_llm  # noqa: E402

PORT = mock_llm.start()
URL = f"http://127.0.0.1:{PORT}"
APIS = {"completions": "openai-completions", "anthropic": "anthropic-messages", "responses": "openai-responses"}
PNG = bytes.fromhex("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c489"
                    "0000000d49444154789c63f8cfc0f01f00050001ff56c7b40000000049454e44ae426082")


def call(*calls):
    return "CALL " + json.dumps(list(calls))


# name -> list of argument lists, one per run, all sharing one session file.
SCENARIOS = {
    "text": [["-p", "first question"]],
    "two_turns": [["-p", "one"], ["-p", "two"]],
    "tools": [["-p", call(["bash", {"command": "echo a"}], ["read", {"path": "f"}])]],
    "tool_error": [["-p", call(["read", {"path": "missing"}])]],
    "edit": [["-p", call(["edit", {"path": "f", "edits": [{"oldText": "file-body", "newText": "changed"}]}])]],
    "image": [["@p.png", "-p", "look"]],
    "file_argument": [["@f", "-p", "see"]],
    "thinking_change": [["--thinking", "high", "-p", "one"], ["--thinking", "low", "-p", "two"]],
    "name": [["--name", "a name", "-p", "one"]],
    "system_change": [["--system-prompt", "alpha", "-p", "one"], ["--system-prompt", "beta", "-p", "two"]],
    "tool_set_change": [["-t", "read", "-p", "one"], ["-t", "bash", "-p", "two"]],
    "unicode": [["-p", "é€😀 \u2028 ‏ end"]],
    "empty_tool_output": [["-p", call(["bash", {"command": "true"}])]],
    "truncated_output": [["-p", call(["bash", {"command": "seq 1 3000"}])]],
}


def run_pair(binaries, writer, reader, api, scenario, base):
    root = base / "run"
    shutil.rmtree(root, ignore_errors=True)
    project, agent, home = root / "project", root / "agent", root / "home"
    for path in (project, agent, home):
        path.mkdir(parents=True)
    (project / "f").write_text("file-body\n")
    (project / "p.png").write_bytes(PNG)
    provider_url = URL if api == "anthropic" else URL + "/v1"
    (agent / "models.json").write_text(json.dumps({"providers": {"mock": {
        "baseUrl": provider_url, "api": APIS[api], "apiKey": "k",
        "models": [{"id": "echo", "reasoning": True, "input": ["text", "image"],
                    "contextWindow": 200000, "maxTokens": 4096}]}}}))
    (agent / "settings.json").write_text(json.dumps(
        {"defaultProvider": "mock", "defaultModel": "echo", "retry": {"enabled": False}}))
    env = {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin:" + os.path.dirname(shutil.which("node")),
           "HOME": str(home), "PI_CODING_AGENT_DIR": str(agent), "PI_OFFLINE": "1", "LANG": "en_US.UTF-8"}
    mock_llm.HITS.clear()  # tool call ids must not depend on earlier runs
    session = root / "session.jsonl"
    statuses = []
    for step in SCENARIOS[scenario]:
        done = subprocess.run([binaries[writer], "--offline", "--approve", "--session", str(session), *step],
                              cwd=project, env=env, input="", capture_output=True, text=True, timeout=60)
        statuses.append(done.returncode)
    written = shape(session)
    mock_llm.LOG.clear()
    done = subprocess.run([binaries[reader], "--offline", "--approve", "--session", str(session), "-p", "FINAL"],
                          cwd=project, env=env, input="", capture_output=True, text=True, timeout=60)
    bodies = [e["body"] for e in mock_llm.LOG if "body" in e]
    sent = []
    if bodies:
        sent = [m for m in bodies[0].get("messages") or bodies[0].get("input") or []
                if m.get("role") not in ("system", "developer")]
    text = json.dumps({"write_status": statuses, "read_status": done.returncode, "sent": sent}, ensure_ascii=False)
    for prefix in (str(root.resolve()), str(root)):
        text = text.replace(prefix, "<ROOT>")
    text = re.sub(r"/[^\s\"\\]*pi-(?:bash|port)[-\w]*\.(?:log|txt)", "<FULL-OUTPUT>", text)
    # Cache markers move with the conversation but identify the same content.
    return json.loads(text), written


def shape(session):
    """Entry types and the keys each carries, in file order."""
    if not session.exists():
        return None
    found = []
    for line in session.read_text(errors="backslashreplace").split("\n"):
        if not line:
            continue
        entry = json.loads(line)
        message = entry.get("message")
        item = [entry.get("type"), sorted(entry)]
        if message:
            item += [message.get("role"), sorted(message)]
            content = message.get("content")
            if isinstance(content, list):
                item.append([(block.get("type"), sorted(block)) for block in content])
        found.append(item)
    return json.loads(json.dumps(found))


def first_difference(left, right):
    a, b = json.dumps(left, ensure_ascii=False), json.dumps(right, ensure_ascii=False)
    at = next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b)))
    start = max(0, at - 120)
    return f"      expected …{a[start:at + 260]}\n      got      …{b[start:at + 260]}"


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    binaries = {"pi": str(Path(sys.argv[1]).resolve(strict=True)), "rust": str(Path(sys.argv[2]).resolve(strict=True))}
    names = sys.argv[3:] or list(SCENARIOS)
    failed = total = 0
    with tempfile.TemporaryDirectory(prefix="cross-") as directory:
        base = Path(directory).resolve()
        for api in APIS:
            for name in names:
                results = {(w, r): run_pair(binaries, w, r, api, name, base)
                           for w in binaries for r in binaries}
                reference, pi_shape = results["pi", "pi"]
                problems = []
                for pair, (observed, _) in results.items():
                    if observed != reference:
                        problems.append(f"    written by {pair[0]}, read by {pair[1]}\n"
                                        + first_difference(reference, observed))
                if results["rust", "rust"][1] != pi_shape:
                    problems.append("    session shape differs\n"
                                    + first_difference(pi_shape, results["rust", "rust"][1]))
                total += 1
                failed += bool(problems)
                print("DIFFER" if problems else "same  ", api, name, flush=True)
                print("\n".join(problems) if problems else "", end="\n" if problems else "")
    print(f"{total - failed} same, {failed} different of {total}")
    return int(failed > 0)


if __name__ == "__main__":
    sys.exit(main())
