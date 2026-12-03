#!/usr/bin/env python3
"""Escape during a branch summary, compared between official Pi and another build.

    summary_cancel.py PI RUST

`streaming`: the provider holds the summary request open. `retry`: the provider
answers 503 and the CLI is waiting out a long retry delay. Both press Escape in
/tree and then record the screen, requests, saved entries and whether the
interface accepts a new prompt. Needs tmux and branch-summaries.py (on main).
"""
import importlib.util
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
SOURCE = Path(os.environ.get("BRANCH_SUMMARIES",
              HERE.parents[2] / "tests/reference/branch-summaries.py"))
spec = importlib.util.spec_from_file_location("summaries", SOURCE)
b = importlib.util.module_from_spec(spec)
spec.loader.exec_module(b)

normal = b.completions


def held(reply, body):
    if reply == "held":
        yield None, {"id": "c", "object": "chat.completion.chunk", "model": body["model"],
                     "choices": [{"index": 0, "delta": {"content": "PARTIAL"}, "finish_reason": None}]}
        time.sleep(20)
    yield from normal("text" if reply == "held" else reply, body)


b.completions = held


def run(binary, scenario, root, provider):
    box = b.Box(root, binary, provider)
    settings = json.loads((box.agent / "settings.json").read_text())
    settings["retry"] = {"baseDelayMs": 30000}
    (box.agent / "settings.json").write_text(json.dumps(settings))
    provider.reply = "held" if scenario == "streaming" else "flaky"
    tmux = ["tmux", "-L", f"cancel-{os.getpid()}-{time.monotonic_ns()}", "-f", "/dev/null"]
    command = "env -i " + " ".join(shlex.quote(f"{k}={v}") for k, v in box.env.items())
    command += " " + shlex.join(box.command) + "; sleep 90"

    def screen():
        text = subprocess.run([*tmux, "capture-pane", "-p", "-J", "-t", "p"],
                              capture_output=True, text=True).stdout
        return [line.strip() for line in text.splitlines() if line.strip()]

    def wait(test, label, timeout=30):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            if test():
                return True
            time.sleep(0.1)
        raise AssertionError(f"timed out waiting for {label}: {screen()[-12:]}")

    def keys(*values):
        subprocess.run([*tmux, "send-keys", "-t", "p", *values], check=True)

    def seen(text):
        return lambda: any(text in line for line in screen())

    subprocess.run([*tmux, "new-session", "-d", "-s", "p", "-x", "160", "-y", "45",
                    "-c", str(box.project), command], check=True)
    try:
        wait(seen("abandoned reply"), "session")
        time.sleep(0.5)
        keys("-l", "/tree")
        time.sleep(0.3)
        keys("Enter")
        wait(seen("Session Tree"), "tree")
        time.sleep(0.3)
        keys("-l", "first branch")
        time.sleep(0.5)
        keys("Enter")
        wait(seen("Summarize with custom prompt"), "summary choice")
        before = box.session.read_bytes()
        keys("Down")
        time.sleep(0.2)
        keys("Enter")
        wait(lambda: provider.requests, "summary request")
        time.sleep(1.5)
        during = screen()[-10:]
        keys("Escape")
        time.sleep(3)
        after = screen()
        result = {"during": during, "after_escape": after[-12:],
                  "session_unchanged": box.session.read_bytes() == before,
                  "summaries": len(box.summaries()), "requests": len(provider.requests)}
        # Leave any reopened tree or dialog, then check that a prompt can be sent.
        keys("Escape")
        time.sleep(0.8)
        keys("Escape")
        time.sleep(0.8)
        provider.reply = "text"
        keys("-l", "after-cancel")
        time.sleep(0.4)
        keys("Enter")
        try:
            wait(seen("FIXTURE-SUMMARY"), "reply to a new prompt", 12)
            result["accepts_prompt"] = True
        except AssertionError:
            result["accepts_prompt"] = False
            result["stuck_screen"] = screen()[-12:]
        return result
    finally:
        subprocess.run([*tmux, "kill-server"], capture_output=True)


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    provider = b.Provider()
    failed = 0
    with tempfile.TemporaryDirectory() as directory:
        for scenario in ("streaming", "retry"):
            outcomes = {}
            for name, binary in zip(("pi", "rust"), sys.argv[1:]):
                try:
                    outcomes[name] = run(Path(binary).resolve(strict=True), scenario,
                                         Path(directory).resolve() / f"{scenario}-{name}", provider)
                except AssertionError as error:
                    outcomes[name] = {"error": str(error)}
            keys = ("session_unchanged", "summaries", "requests", "accepts_prompt")
            same = all(outcomes["pi"].get(k) == outcomes["rust"].get(k) is not None for k in keys)
            failed += not same
            print("MATCH" if same else "DIFFER", scenario)
            print(json.dumps(outcomes, indent=1))
    return int(failed > 0)


if __name__ == "__main__":
    sys.exit(main())
