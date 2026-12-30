"""Whole runs of both programs against a real llama.cpp server with the small trained model of
model_train.py. Used by test_turns.py.

  TYPO_LLAMA_SERVER   the llama-server executable (or TYPO_LLAMA_URL, one that already runs)
  TYPO_MODEL          the folder model_train.py wrote
"""
import atexit
import glob
import json
import os
import re
import socket
import subprocess
import threading
import time
import urllib.request

from support import RUST, TYPO, Skip

# A closed port: the request fails at once in both programs, with the session written and the
# exit code set. What tests show with it does not depend on a model.
CLOSED = {"url": "http://127.0.0.1:9", "settings": {"retry": {"enabled": False}}}
APIS = ("openai-completions", "openai-responses", "anthropic-messages")
_lock = threading.Lock()
_url = None


def server():
    """The address of the server, started once for all tests and stopped at the end."""
    global _url
    with _lock:
        if _url:
            return _url
        if os.environ.get("TYPO_LLAMA_URL"):
            _url = os.environ["TYPO_LLAMA_URL"]
            return _url
        binary, folder = os.environ.get("TYPO_LLAMA_SERVER"), os.environ.get("TYPO_MODEL")
        if not binary or not folder:
            raise Skip("set TYPO_LLAMA_SERVER and TYPO_MODEL (see tests/model_train.py)")
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            port = probe.getsockname()[1]
        process = subprocess.Popen(
            [binary, "-m", f"{folder}/model.gguf", "--jinja", "--chat-template-file", f"{folder}/template.jinja",
             "--host", "127.0.0.1", "--port", str(port), "-c", "65536", "--parallel", "4", "-t", "2", "--temp", "0",
             "--no-cache-prompt", "-cram", "0"],
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        atexit.register(lambda: (process.kill(), process.wait()))
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        for _ in range(300):
            try:
                opener.open(f"http://127.0.0.1:{port}/health", timeout=1)
                _url = f"http://127.0.0.1:{port}"
                return _url
            except OSError:
                time.sleep(0.1)
        raise AssertionError("llama-server did not start")


class Side:
    """One of the two programs with its own HOME and project folder."""

    def __init__(self, case, name, program, api="openai-completions", settings=None, url=None):
        self.case, self.name, self.program = case, name, program
        self.home, self.work = f"{case.root}/{name}/home", f"{case.root}/{name}/work"
        self.agent = f"{self.home}/.typo/agent"
        os.makedirs(self.agent)
        os.makedirs(self.work)
        url = url or server()
        base = url if api == "anthropic-messages" else url + "/v1"
        models = {"providers": {"local": {"baseUrl": base, "apiKey": "unused", "api": api, "models": [
            {"id": "small", "contextWindow": 60000, "maxTokens": 2000}]}}}
        with open(f"{self.agent}/models.json", "w") as file:
            json.dump(models, file)
        with open(f"{self.agent}/settings.json", "w") as file:
            json.dump({"permissionMode": "unrestricted", **(settings or {})}, file)
        self.env = {**case.env, "HOME": self.home}

    def run(self, *arguments, **options):
        return self.case.run(self.program, *arguments, env=self.env, cwd=self.work, **options)

    def rpc(self):
        return Rpc(self)

    def sessions(self):
        return sorted(glob.glob(f"{self.agent}/sessions/**/*.jsonl", recursive=True))

    def session(self):
        files = self.sessions()
        assert len(files) == 1, files
        with open(files[0]) as file:
            return [json.loads(line) for line in file]


class Rpc:
    """A running --mode rpc process."""

    def __init__(self, side, *arguments):
        self.process = side.case.start(side.program, "--mode", "rpc", *arguments, env=side.env, cwd=side.work)
        self.lines = []

    def send(self, **command):
        self.process.stdin.write(json.dumps(command).encode() + b"\n")
        self.process.stdin.flush()

    def until(self, check, seconds=30):
        """Read events until one satisfies `check`, and return it."""
        timer = threading.Timer(seconds, self.process.kill)
        timer.start()
        try:
            for line in self.process.stdout:
                event = json.loads(line)
                self.lines.append(event)
                if check(event):
                    return event
        finally:
            timer.cancel()
        raise AssertionError(f"the expected event did not come after {self.lines[-3:]}")

    def ask(self, kind, **fields):
        self.send(type=kind, id=kind, **fields)
        return self.until(lambda event: event.get("type") == "response" and event.get("id") == kind)

    def settled(self):
        return self.until(lambda event: event.get("type") == "agent_settled")

    def end(self):
        self.process.stdin.close()
        rest = [json.loads(line) for line in self.process.stdout]
        self.lines += rest
        return self.process.wait(10)


def sides(case, api="openai-completions", settings=None, url=None):
    """Both programs; without an address they talk to the real server, which must be there."""
    if not os.path.exists(RUST):
        raise Skip(f"no Rust reference at {RUST}")
    return Side(case, "asmb", TYPO, api, settings, url), Side(case, "rust", RUST, api, settings, url)


VOLATILE = {"timestamp", "durationMs", "startedAt", "finishedAt", "timeToFirstTokenMs", "responseId"}


def plain(value, side, ids=None):
    """A value without what differs between any two runs: times, random ids, folders."""
    ids = {} if ids is None else ids

    def name(kind, identity):
        return f"{kind}{ids.setdefault(identity, len(ids))}" if isinstance(identity, str) and identity else identity

    def walk(node):
        if isinstance(node, dict):
            out = {}
            for key, item in node.items():
                if key in VOLATILE:
                    out[key] = "*"
                elif key in ("id", "parentId", "toolCallId", "targetId", "fromId", "leafId", "entryId", "sessionId"):
                    out[key] = name("id", item)
                elif key == "textSignature" and isinstance(item, str):
                    out[key] = re.sub(r'"id":"[^"]*"', '"id":""', item)
                elif key == "thinkingSignature" and isinstance(item, str) and item.startswith("{"):
                    out[key] = re.sub(r'"(id|encrypted_content)":"[^"]*"', "", item)
                else:
                    out[key] = walk(item)
            return out
        if isinstance(node, list):
            return [walk(item) for item in node]
        if isinstance(node, str):
            node = node.replace(f"{side.case.root}/{side.name}/", "/ROOT/").replace(f"-{side.name}-", "-SIDE-")
            return re.sub(r"/\d{4}-\d\d-\d\dT[-0-9]*Z_[-0-9a-f]*\.jsonl", "/SESSION.jsonl", re.sub(r"after \d+ ms", "after N ms", node))
        return node

    return walk(value)


def joined(events):
    """Neighbouring deltas of one block as one: how the text is cut depends on the network."""
    out = []
    for event in events:
        update = event.get("assistantMessageEvent") if event.get("type") == "message_update" else None
        if update and update.get("type", "").endswith("_delta"):
            last = out[-1].get("assistantMessageEvent") if out and out[-1].get("type") == "message_update" else None
            if last and last.get("type") == update["type"] and last.get("contentIndex") == update.get("contentIndex"):
                last["delta"] += update["delta"]
                out[-1] = {**event, "assistantMessageEvent": {**update, "delta": last["delta"]}}
                continue
        out.append(event)
    return out
