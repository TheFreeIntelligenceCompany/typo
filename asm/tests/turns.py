"""Whole runs of both programs against a real llama.cpp server with the published model of
fetch_model.py. Used by the tests marked with @turns.whole.

  TYPO_LLAMA_SERVER   the llama-server executable
  TYPO_MODEL          the file fetch_model.py wrote; any other file is refused

The model decides what it says, so tests check what a run did (tools, files, events, the
session) and compare the programs with `alike`, never with a fixed wording. To let both get
the same answers, these tests run one at a time, in one folder of a constant name: the
requests of the two programs are then the same bytes, and the server keeps the long system
prompt instead of reading it again.
"""
import atexit
import glob
import json
import os
import re
import shutil
import socket
import subprocess
import threading
import time
import urllib.request

import fetch_model
from support import RUST, TYPO, Skip

# A closed port: the request fails at once in both programs, with the session written and the
# exit code set. What tests show with it does not depend on a model.
CLOSED = {"url": "http://127.0.0.1:9", "settings": {"retry": {"enabled": False}}}
APIS = ("openai-completions", "openai-responses", "anthropic-messages")
KEY = "sk-right-0123456789"
WAIT = 120      # seconds for an answer on a slow machine

# What the model is asked. Each prompt gives the same kind of answer every time.
HELLO = "Say hello."
GOODBYE = "Say goodbye."
COUNT = "What are the numbers from 1 to 40? List them on one line, separated by spaces."
UNICODE = 'Use the bash tool to run: echo "naïve 日本語 😀"'
SUM = "What is 2+3?"
LIST = "Use the bash tool to run: ls"
SLEEP = "Use the bash tool to run: sleep 47"
LOOK = 'Reply with the sentence "I will look now." followed by a bash tool call that runs: echo looked'
TWICE = ("Call the bash tool two times in the same reply: first with the command `sleep 1; echo first`, "
         "second with the command `sleep 1; echo second`.")
WRITE = 'Use the write tool to create made.txt with the content "hello".'
EDIT = 'Use the edit tool to replace "two" with "three" in made.txt.'
READ = "Use the read tool to read made.txt, then say done."
READ_URL = "Use the read tool to read file://notes.txt"
READ_MISSING = "Use the read tool to read missing.txt."

_servers = {}
_checked = {}


def whole(function):
    """Marks a test that talks to the model: run.py runs these one after the other, in one folder."""
    function.whole = True
    return function


def server(reasoning="off"):
    """The address of the server, started once for all tests and stopped at the end. Requests of
    two of the APIs cannot turn the model's reasoning on, so those tests ask for a second one."""
    if reasoning in _servers:
        return _servers[reasoning]
    binary, model = os.environ.get("TYPO_LLAMA_SERVER"), os.environ.get("TYPO_MODEL")
    if not binary or not model:
        raise Skip("set TYPO_LLAMA_SERVER and TYPO_MODEL (see tests/fetch_model.py)")
    if model not in _checked:
        _checked[model] = fetch_model.problem(model)
    assert not _checked[model], _checked[model]
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    # the other tests, some of which measure time, go first
    process = subprocess.Popen(
        ["nice", "-n", "10", binary, "-m", model, "--jinja", "--reasoning", reasoning, "--temp", "0",
         "--host", "127.0.0.1", "--port", str(port), "--parallel", "1", "-c", "10240", "-cram", "2048"],
        stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        env={"PATH": os.environ["PATH"], "HOME": "/nonexistent", "LLAMA_API_KEY": KEY})
    atexit.register(lambda: (process.kill(), process.wait()))
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    for _ in range(600):
        assert process.poll() is None, "llama-server ended at once"
        try:
            opener.open(f"http://127.0.0.1:{port}/health", timeout=1)
            _servers[reasoning] = f"http://127.0.0.1:{port}"
            return _servers[reasoning]
        except OSError:
            time.sleep(0.1)
    raise AssertionError("llama-server did not start")


class Side:
    """One of the two programs with its own HOME and project folder. When it talks to the model,
    the project folder has the same path for both: `work` puts this side's there."""

    def __init__(self, case, name, program, api="openai-completions", settings=None, url=None, model=None):
        self.case, self.name, self.program = case, name, program
        self.home, self.own = f"{case.root}/{name}/home", f"{case.root}/{name}/work"
        self.place = None if url == CLOSED["url"] else f"{case.root}/project"
        self.agent = f"{self.home}/.typo/agent"
        os.makedirs(self.agent)
        os.makedirs(self.own)
        url = url or server()
        base = url if api == "anthropic-messages" else url + "/v1"
        models = {"providers": {"local": {"baseUrl": base, "apiKey": KEY, "api": api, "models": [
            {"id": "small", "contextWindow": 60000, "maxTokens": 2000, **(model or {})}]}}}
        with open(f"{self.agent}/models.json", "w") as file:
            json.dump(models, file)
        with open(f"{self.agent}/settings.json", "w") as file:
            json.dump({"permissionMode": "unrestricted", **(settings or {})}, file)
        self.env = {**case.env, "HOME": self.home}

    @property
    def work(self):
        if not self.place:
            return self.own
        if self.case.placed is not self:
            if self.case.placed:
                os.rename(self.place, self.case.placed.own)
            os.rename(self.own, self.place)
            self.case.placed = self
        return self.place

    def run(self, *arguments, **options):
        options.setdefault("timeout", WAIT)
        return self.case.run(self.program, *arguments, env=self.env, cwd=self.work, **options)

    def rpc(self):
        return Rpc(self, "-ns")

    def sessions(self):
        return sorted(glob.glob(f"{self.agent}/sessions/**/*.jsonl", recursive=True))

    def session(self):
        files = self.sessions()
        assert len(files) == 1, files
        with open(files[0]) as file:
            return [json.loads(line) for line in file]

    def put(self, files):
        for name, content in files.items():
            with open(f"{self.work}/{name}", "w") as file:
                file.write(content)


class Rpc:
    """A running --mode rpc process."""

    def __init__(self, side, *arguments):
        self.process = side.case.start(side.program, "--mode", "rpc", *arguments, env=side.env, cwd=side.work)
        self.lines = []

    def send(self, **command):
        self.process.stdin.write(json.dumps(command).encode() + b"\n")
        self.process.stdin.flush()

    def until(self, check, seconds=WAIT):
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


def sides(case, api="openai-completions", settings=None, url=None, model=None):
    """Both programs; without an address they talk to the real server, which must be there.
    What an earlier call made in this test is removed."""
    if not os.path.exists(RUST):
        raise Skip(f"no Rust reference at {RUST}")
    for name in ("asmb", "rust", "project"):
        shutil.rmtree(f"{case.root}/{name}", ignore_errors=True)
    case.placed = None      # whose project folder is in place
    return (Side(case, "asmb", TYPO, api, settings, url, model), Side(case, "rust", RUST, api, settings, url, model))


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
            node = node.replace(f"{side.case.root}/project", "/ROOT/work").replace(f"{side.case.root}/{side.name}/", "/ROOT/").replace(f"-{side.name}-", "-SIDE-")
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


# what a program says itself; everything else may follow from the model's words
OWN = {"type", "role", "stopReason", "reason", "toolName", "contentIndex", "api", "provider", "model", "success", "command",
       "customType", "display", "exitCode", "cancelled", "truncated", "name", "modelId", "thinkingLevel", "level", "cwd", "version"}


def alike(ours, theirs, what=""):
    """Fail unless both values are the same in everything the programs decide. Only words of the
    model may differ: a text, a thought, an argument. Until the first such difference all the
    rest must be equal, member order and the number of tokens in each request included. After
    it, sizes, results and later steps may follow the model; names, order and kinds may not.
    Returns whether the model said the same to both."""
    same_words = True

    def kind(node):
        return (node.get("type"), node.get("role")) if isinstance(node, dict) else type(node)

    def size(usage):            # how much of a request was cached depends on the one before
        return sum(usage.get(name) or 0 for name in ("input", "cacheRead", "cacheWrite"))

    def walk(a, b, path, key, spoken):
        nonlocal same_words
        problem = f"{what}{path}:\n  actual   {str(a)[:600]}\n  expected {str(b)[:600]}"
        assert type(a) is type(b), problem
        if isinstance(a, dict):
            if key in ("arguments", "args") and a != b:
                same_words = False
                return
            assert list(a) == list(b), problem
            if "role" in a or key == "assistantMessageEvent":
                spoken = a.get("role", "assistant") == "assistant"
            if same_words and a.get("role") == "assistant" and a.get("usage") and b.get("usage"):
                # before the words: another request must not pass as another answer to the same one
                sizes = size(a["usage"]), size(b["usage"])
                assert sizes[0] == sizes[1], f"{what}{path}: requests of {sizes[0]} and {sizes[1]} tokens\n{problem}"
            if "input" in a and "cacheRead" in a:
                assert not same_words or (size(a) == size(b) and a["output"] == b["output"]), problem
                return
            for name in a:
                walk(a[name], b[name], f"{path}.{name}", name, spoken)
        elif isinstance(a, list):
            for number, (x, y) in enumerate(zip(a, b)):
                if kind(x) != kind(y):
                    break
                walk(x, y, f"{path}[{number}]", key, spoken)
            assert not same_words or [kind(x) for x in a] == [kind(x) for x in b], problem
        elif a != b:
            assert key not in OWN and bool(a) == bool(b), problem
            if same_words:
                assert spoken and isinstance(a, str), problem
                same_words = False

    assert not isinstance(ours, tuple), "compare lists"
    walk(ours, theirs, "", "", False)
    return same_words


LETTERS = {"session": "S", "agent_start": "A", "turn_start": "T", "message_start": "s", "message_update": "u", "message_end": "e",
           "tool_execution_start": "x", "tool_execution_update": "y", "tool_execution_end": "z", "turn_end": "t", "agent_end": "E",
           "agent_settled": "Q"}


def account(events, entries, what=""):
    """Fail unless one program's events of whole runs fit together and tell the same as its
    session: the order of events, the pieces and the whole of each message, calls and results."""
    order = "".join(LETTERS[event["type"]] for event in events)
    assert re.fullmatch("S?(A(T(se)*su*e(x|y|z)*(se)*t)+EQ?)+", order), f"{what}: {order}"
    messages, pieces, started, ended, said = [], {}, [], [], []
    for event in events:
        kind, message = event["type"], event.get("message")
        if kind == "agent_start":
            said = []
        elif kind == "message_start":
            pieces = {}
        elif kind == "message_update":
            update = event["assistantMessageEvent"]
            if update["type"].endswith("_delta"):
                index = update["contentIndex"]
                pieces[index] = pieces.get(index, "") + update["delta"]
        elif kind == "message_end":
            messages.append(message)
            said.append(message)
            if message["role"] == "assistant":
                for index, part in enumerate(message["content"]):
                    whole_part = part.get("text", part.get("thinking", part.get("arguments")))
                    piece = pieces.get(index, "")
                    if part["type"] == "toolCall":
                        piece = json.loads(piece or "{}")
                    assert piece == whole_part, f"{what}: {piece!r} became {whole_part!r}"
                calls = [part["id"] for part in message["content"] if part["type"] == "toolCall"]
                assert (message["stopReason"] == "toolUse") == bool(calls), message
                started, ended = [], []
        elif kind == "tool_execution_start":
            started.append(event["toolCallId"])
        elif kind == "tool_execution_end":
            ended.append(event["toolCallId"])
        elif kind == "turn_end":
            results = [m["toolCallId"] for m in event["toolResults"]]
            assert calls == results == started and sorted(ended) == sorted(calls), f"{what}: {calls} {started} {ended} {results}"
        elif kind == "agent_end":
            assert event["messages"] == said, f"{what}: agent_end has other messages"
    kept = [entry["message"] for entry in entries if entry["type"] == "message" and entry["message"]["role"] != "system"]
    assert kept == [m for m in messages if m["role"] != "system"], f"{what}: the session has other messages\n{kept}\n{messages}"


def answer(entries):
    """The text of the last assistant message, or "" without one."""
    last = [e["message"]["content"] for e in entries if e.get("message", {}).get("role") == "assistant"][-1:]
    return "".join(part["text"] for content in last for part in content if part["type"] == "text")


def calls(entries):
    """(tool, arguments, is an error, text of the result) of every call in a session."""
    results = {e["message"]["toolCallId"]: e["message"] for e in entries if e.get("message", {}).get("role") == "toolResult"}
    return [(part["name"], part["arguments"], results[part["id"]]["isError"], results[part["id"]]["content"][0]["text"])
            for e in entries if e.get("message", {}).get("role") == "assistant"
            for part in e["message"]["content"] if part["type"] == "toolCall"]
