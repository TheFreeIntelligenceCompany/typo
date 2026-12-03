#!/usr/bin/env python3
"""Transcript search cases beyond tests/reference/fullscreen-search-parity.py.

    search_extra.py PI RUST

Both binaries open the same long session in tmux with search bound to F4. Each
step records which transcript markers and which match counter are visible; the
two builds must agree. Needs tmux.
"""
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile
import time


def session(root, project):
    rows = [{"type": "session", "version": 3, "id": "search", "timestamp": "2026-01-01T00:00:00.000Z",
             "cwd": str(project)}]
    parent = None
    for n in range(40):
        role = "assistant" if n % 2 else "user"
        # All matches sit well above the opening view. The builds space messages
        # differently, so a match near the view would make the first selection differ.
        word = "Needle" if n in (3, 10, 17) else "straw"
        text = f"entry-{n:02} {word}"
        message = {"role": role, "timestamp": n + 1, "content": [{"type": "text", "text": text}]}
        if role == "assistant":
            message.update(api="openai-completions", provider="fixture", model="local", stopReason="stop",
                           usage={"input": 1, "output": 1, "cacheRead": 0, "cacheWrite": 0, "totalTokens": 2,
                                  "cost": {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0, "total": 0}})
        rows.append({"type": "message", "id": f"m{n}", "parentId": parent,
                     "timestamp": "2026-01-01T00:00:00.000Z", "message": message})
        parent = f"m{n}"
    path = root / "session.jsonl"
    path.write_text("".join(json.dumps(r) + "\n" for r in rows))
    return path


STEPS = [
    ("open and type a lowercase query", [("F4",), ("-l", "needle")]),
    ("next match with enter", [("Enter",)]),
    ("next match with ctrl+g", [("C-g",)]),
    ("wrap to another match", [("Enter",)]),
    ("close with escape", [("Escape",)]),
    ("reopen", [("F4",)]),
    ("query with no match", [("BSpace",)] * 12 + [("-l", "zzz-absent")]),
    ("close after no match", [("Escape",)]),
    ("editor still takes text", [("-l", "typed-after-search")]),
]


def run(binary, root):
    project, agent = root / "project", root / "agent"
    project.mkdir(parents=True)
    agent.mkdir()
    (agent / "settings.json").write_text(json.dumps({"quietStartup": True, "defaultProvider": "fixture",
                                                     "defaultModel": "local"}))
    (agent / "models.json").write_text(json.dumps({"providers": {"fixture": {
        "baseUrl": "http://127.0.0.1:9/v1", "api": "openai-completions", "apiKey": "x",
        "models": [{"id": "local"}]}}}))
    (agent / "keybindings.json").write_text(json.dumps({"tui.altScreen.search": "f4"}))
    env = {"PATH": os.environ["PATH"], "HOME": str(root), "TERM": "xterm-256color",
           "PI_CODING_AGENT_DIR": str(agent), "PI_OFFLINE": "1", "LANG": "en_US.UTF-8"}
    command = "env -i " + " ".join(shlex.quote(f"{k}={v}") for k, v in env.items())
    command += " " + shlex.join([binary, "--offline", "--session", str(session(root, project))]) + "; sleep 60"
    tmux = ["tmux", "-L", f"search-{os.getpid()}-{time.monotonic_ns()}", "-f", "/dev/null"]

    def screen():
        return subprocess.run([*tmux, "capture-pane", "-p", "-t", "p"], capture_output=True, text=True).stdout

    def state():
        text = screen()
        counter = re.search(r"\b(\d+)\s*(?:/|of)\s*(\d+)\b(?!k)", "\n".join(
            line for line in text.splitlines() if any(c in line for c in "┌│└") or "match" in line.lower()))
        needles = set(re.findall(r"entry-(\d\d) Needle", text))
        # Spacing differs between the builds, so compare only whether the selected
        # match is on screen, not every row around it.
        selected = counter and ("03", "10", "17")[int(counter.group(1)) - 1]
        return {"selected_visible": selected in needles if selected else None,
                "counter": counter and "/".join(counter.groups()),
                "no_match": bool(re.search(r"(?i)no (match|result)", text) or re.search(r"\b0\s*/\s*0\b", text)),
                "typed": "typed-after-search" in text and "┌" not in text}

    subprocess.run([*tmux, "new-session", "-d", "-s", "p", "-x", "90", "-y", "22", "-c", str(project), command],
                   check=True)
    try:
        end = time.monotonic() + 30
        while "entry-39" not in screen():
            assert time.monotonic() < end, screen()
            time.sleep(0.1)
        time.sleep(1.5)
        results = []
        for label, keys in STEPS:
            for key in keys:
                subprocess.run([*tmux, "send-keys", "-t", "p", *key], check=True)
                time.sleep(0.15)
            time.sleep(1.2)
            results.append((label, state(), screen()))
        return results
    finally:
        subprocess.run([*tmux, "kill-server"], capture_output=True)


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    with tempfile.TemporaryDirectory() as directory:
        pi, rust = (run(str(Path(b).resolve(strict=True)), Path(directory).resolve() / name)
                    for name, b in zip(("pi", "rust"), sys.argv[1:]))
    failed = 0
    for (label, left, pi_screen), (_, right, rust_screen) in zip(pi, rust):
        same = left == right
        failed += not same
        print("MATCH" if same else "DIFFER", label, left if same else "")
        if not same:
            print("  pi  ", left, "\n  rust", right)
            for name, text in (("pi", pi_screen), ("rust", rust_screen)):
                print(f"--- {name} screen")
                print("\n".join(line.rstrip() for line in text.splitlines() if line.strip()))
    print(f"{len(pi) - failed} of {len(pi)} steps match")
    return int(failed > 0)


if __name__ == "__main__":
    sys.exit(main())
