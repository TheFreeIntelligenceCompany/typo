#!/usr/bin/env python3
"""Compare file mutation queue scheduling across spellings, batches and kinds.

Usage: python3 tests/reference/mutation-queue-ordering.py PI_BINARY RUST_BINARY [SCENARIO]

Scenarios: alias-chain, alias-mixed, split-batches, nested-alias, prep-failure,
blocked-preparation, hooks-transcript, cancel-preparation, cancel-execution.

Every scenario drives one shared file through relative, absolute, dotdot and
symlink spellings, with built-in, extension, MCP and nested Code Mode siblings
in the same batch, so the comparison shows which call order the reference queue
guarantees. The barrier fixture (`tests/fixtures/mutation_queue_ordering.mjs`)
uses files rather than sleeps to order the siblings.
"""
import http.server
import json
import os
from pathlib import Path
import queue
import re
import subprocess
import sys
import tempfile
import threading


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

FIXTURE = Path(__file__).resolve().parent.parent / "fixtures" / "mutation_queue_ordering.mjs"
MCP_FIXTURE = Path(__file__).resolve().parent.parent / "fixtures" / "mcp_out_of_order.py"
JSON_SCENARIOS = ("alias-chain", "alias-mixed", "split-batches", "nested-alias",
                  "prep-failure", "blocked-preparation", "hooks-transcript")
RPC_SCENARIOS = ("cancel-preparation", "cancel-execution")
SCENARIOS = JSON_SCENARIOS + RPC_SCENARIOS


def call(index, call_id, name, args):
    return {"index": index, "id": call_id, "type": "function",
            "function": {"name": name, "arguments": json.dumps(args)}}


def probe(index, call_id, args):
    return call(index, call_id, "probe", args)


def alias_chain(root):
    return [[
        call(0, "write-relative", "write", {"path": "target.txt", "content": "1"}),
        call(1, "edit-dot", "edit", {"path": "./target.txt",
                                     "edits": [{"oldText": "1", "newText": "12"}]}),
        call(2, "edit-absolute", "edit", {"path": str(root / "target.txt"),
                                          "edits": [{"oldText": "12", "newText": "123"}]}),
        call(3, "edit-symlink", "edit", {"path": "link.txt",
                                         "edits": [{"oldText": "123", "newText": "1234"}]}),
        call(4, "edit-dotdot", "edit", {"path": "sub/../target.txt",
                                        "edits": [{"oldText": "1234", "newText": "12345"}]}),
        call(5, "shell", "bash", {"command": "sleep 0.2; printf fast"}),
    ]]


def alias_mixed(root):
    source = ('await tools.edit({path:"link.txt",edits:[{oldText:"a",newText:"ab"}]}); '
              'text("script-done");')
    return [[
        call(0, "write", "write", {"path": "target.txt", "content": "a"}),
        call(1, "script", "codemode", {"code": source}),
        probe(2, "probe", {"waitForText": [{"path": str(root / "target.txt"), "text": "ab"}],
                           "observe": str(root / "target.txt")}),
        call(3, "shell", "bash", {"command": "printf fast"}),
    ]]


def split_batches(root):
    return [
        [
            call(0, "write", "write", {"path": "target.txt", "content": "one"}),
            call(1, "edit-link", "edit", {"path": "link.txt",
                                          "edits": [{"oldText": "one", "newText": "two"}]}),
            call(2, "write-sub", "write", {"path": "sub/target.txt", "content": "sub-one"}),
        ],
        [
            call(0, "edit", "edit", {"path": "target.txt",
                                     "edits": [{"oldText": "two", "newText": "three"}]}),
            call(1, "edit-sub", "edit", {"path": "sub/../sub/./target.txt",
                                         "edits": [{"oldText": "sub-one", "newText": "sub-two"}]}),
        ],
    ]


def nested_alias(root):
    source = ('await Promise.all(['
              'tools.write({path:"target.txt",content:"n1"}),'
              'tools.edit({path:"link.txt",edits:[{oldText:"n1",newText:"n2"}]}),'
              'tools.bash({command:"touch nested-called"})]); text("nested-done");')
    return [[
        call(0, "script", "codemode", {"code": source}),
        call(1, "write", "write", {"path": "target.txt", "content": "top"}),
        call(2, "mcp", "mcp__docs__probe", {"label": "fast"}),
    ]]


def prep_failure(root):
    return [[
        call(0, "write-first", "write", {"path": "target.txt", "content": "first"}),
        call(1, "write-invalid", "write", {"path": "target.txt"}),
        call(2, "write-second", "write", {"path": "target.txt", "content": "second"}),
    ]]


def blocked_preparation(root):
    # A blocked call never reaches the tool, so it must not hold the queue its
    # same-file sibling needs.
    return [[
        call(0, "write-blocked", "write",
             {"path": "target.txt", "content": "blocked", "block": "yes"}),
        call(1, "edit", "edit", {"path": "link.txt",
                                 "edits": [{"oldText": "original", "newText": "edited"}]}),
    ]]


def hooks_transcript(root):
    source = 'await tools.edit({path:"link.txt",edits:[{oldText:"b",newText:"c"}]}); text("code");'
    return [[
        call(0, "write", "write", {"path": "target.txt", "content": "a"}),
        call(1, "edit", "edit", {"path": "link.txt",
                                 "edits": [{"oldText": "a", "newText": "b"}]}),
        call(2, "shell", "bash", {"command": "printf fast"}),
        call(3, "script", "codemode", {"code": source}),
    ]]


def rpc_turns(root, scenario):
    if scenario == "cancel-preparation":
        return [
            [
                call(0, "write-first", "write", {"path": "target.txt", "content": "first"}),
                probe(1, "probe", {"prep": str(root / "prep-probe")}),
                call(2, "write-second", "write", {"path": "target.txt", "content": "second"}),
            ],
            [call(0, "write-after", "write", {"path": "target.txt", "content": "after"})],
        ]
    return [
        [
            call(0, "write", "write", {"path": "target.txt", "content": "a"}),
            call(1, "edit", "edit", {"path": "link.txt",
                                     "edits": [{"oldText": "a", "newText": "b"}]}),
            probe(2, "probe", {"ready": str(root / "ready-probe"), "holdAbort": True}),
        ],
        [call(0, "write-after", "write", {"path": "target.txt", "content": "after"})],
    ]


class Provider(http.server.BaseHTTPRequestHandler):
    turns = []
    count = 0

    def do_POST(self):
        self.rfile.read(int(self.headers["Content-Length"]))
        index = Provider.count
        Provider.count += 1
        calls = Provider.turns[index] if index < len(Provider.turns) else []
        if calls:
            chunk = {"choices": [{"index": 0, "delta": {"tool_calls": calls},
                                  "finish_reason": "tool_calls"}]}
        else:
            chunk = {"choices": [{"index": 0, "delta": {"content": "done"}, "finish_reason": "stop"}]}
        body = ("data: " + json.dumps(chunk) + "\n\ndata: [DONE]\n\n").encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_args):
        pass


def start_provider(root, turns):
    Provider.turns = turns
    Provider.count = 0
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    agent = root / "agent"
    agent.mkdir(exist_ok=True)
    (agent / "models.json").write_text(json.dumps({"providers": {"local": {
        "api": "openai-completions",
        "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
        "apiKey": "fixture",
        "models": [{"id": "test", "contextWindow": 100000, "maxTokens": 1024}],
    }}}))
    return server


def prepare_root(root):
    (root / "target.txt").write_text("original")
    (root / "link.txt").symlink_to("target.txt")
    (root / "sub").mkdir()


def scenario_env(root, scenario):
    env = dict(_inherited(), HOME=str(root), PI_CODING_AGENT_DIR=str(root / "agent"),
               PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
    env.pop("MUTATION_HOOK_LOG", None)
    env.pop("MUTATION_HOOK_REWRITE", None)
    env.pop("MUTATION_PREP_HOOK", None)
    if scenario == "hooks-transcript":
        env["MUTATION_HOOK_LOG"] = str(root / "lifecycle")
        env["MUTATION_HOOK_REWRITE"] = "1"
    if scenario == "cancel-preparation":
        env["MUTATION_PREP_HOOK"] = "1"
    if scenario == "blocked-preparation":
        env["MUTATION_PREP_HOOK"] = "1"
        env["MUTATION_BLOCK"] = "1"
    return env


def tools_for(scenario):
    return {
        "alias-chain": "write,edit,bash",
        "alias-mixed": "write,edit,bash,codemode,probe",
        "split-batches": "write,edit",
        "nested-alias": "write,edit,codemode,bash,mcp__docs__probe",
        "prep-failure": "write",
        "blocked-preparation": "write,edit",
        "hooks-transcript": "write,edit,bash,codemode",
        "cancel-preparation": "write,probe",
        "cancel-execution": "write,edit,probe",
    }[scenario]


def use_mcp(scenario):
    return scenario == "nested-alias"


def normalize(text, root):
    text = text.replace(str(root.resolve()), "<root>").replace(str(root), "<root>")
    return re.sub(r"Wall time [0-9.]+ seconds", "Wall time <t> seconds", text)


def text_of(content):
    content = content or []
    return content[0].get("text", "") if content else ""


def collect(frames, root):
    starts, updates, ends, results = [], [], [], []
    for frame in frames:
        kind = frame.get("type")
        if kind == "tool_execution_start":
            starts.append(frame["toolCallId"])
        elif kind == "tool_execution_update":
            partial = frame.get("partialResult", {})
            text = normalize(text_of(partial.get("content")), root)
            if frame["toolCallId"] == "script" and partial.get("details", {}).get("calls"):
                # Concurrent nested calls finish in wall-clock order; the record
                # keeps a slot per call, so compare the slots, not their order.
                text = ",".join(sorted(f'{entry["id"]}:{entry["status"]}'
                                       for entry in partial["details"]["calls"]))
            updates.append((frame["toolCallId"], text))
        elif kind == "tool_execution_end":
            ends.append((frame["toolCallId"], frame.get("isError", False),
                         normalize(text_of(frame.get("result", {}).get("content")), root)))
        elif kind == "message_end" and frame.get("message", {}).get("role") == "toolResult":
            message = frame["message"]
            results.append((message["toolCallId"], message.get("isError", False),
                            normalize(text_of(message.get("content")), root)))
    return {"starts": starts, "updates": updates, "ends": ends, "results": results}


def mutation_order(ends, ids):
    return [call_id for call_id, *_ in ends if call_id in ids]


# Only compare what the reference queue actually guarantees. Sibling tools that
# touch independent files finish in wall-clock order, so their end order and
# update order differ between runs; the transcript and preparation order, the
# order of same-file mutations and the final file contents are deterministic.
FILTER = {
    "alias-chain": {"queue": {"write-relative", "edit-dot", "edit-absolute",
                              "edit-symlink", "edit-dotdot"}},
    "alias-mixed": {"queue": {"write", "script/1"}, "updates": {"script"}},
    "split-batches": {"queue": {"write", "edit-link"}},
    # Three nested calls finish concurrently, so intermediate snapshots carry
    # the completed subset in wall-clock order; only the last one is stable.
    "nested-alias": {"queue": {"write", "script/1", "script/2"}, "final_update": {"script"}},
    "prep-failure": {"queue": {"write-first", "write-second"}},
    "blocked-preparation": {"queue": {"edit"}},
    "hooks-transcript": {"updates": {"script"},
                         "lifecycle": {"write", "edit", "script", "script/1"}},
    "cancel-preparation": {"queue": {"write-first", "write-second"}},
    "cancel-execution": {"queue": {"write", "edit"}},
}


def focus(observed, scenario):
    kept = FILTER[scenario]
    for field in ("updates", "lifecycle"):
        if field in kept:
            observed[field] = [entry for entry in observed[field] if entry[0] in kept[field]]
    for field in ("final_update",):
        if field in kept:
            last = {}
            for call_id, text in observed["updates"]:
                if call_id in kept[field]:
                    last[call_id] = text
            observed["updates"] = sorted(last.items())
    return observed


def run_json(binary, scenario):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        prepare_root(root)
        cases = {
            "alias-chain": alias_chain,
            "alias-mixed": alias_mixed,
            "split-batches": split_batches,
            "nested-alias": nested_alias,
            "prep-failure": prep_failure,
            "blocked-preparation": blocked_preparation,
            "hooks-transcript": hooks_transcript,
        }
        turns = cases[scenario](root)
        agent = root / "agent"
        server = start_provider(root, turns)
        if use_mcp(scenario):
            (agent / "mcp.json").write_text(json.dumps({"mcpServers": {
                "docs": {"command": sys.executable, "args": [str(MCP_FIXTURE)],
                         "exposure": "direct", "env": {"MCP_BATCH_PEER": "fast"}},
            }}))
        try:
            process = subprocess.run(
                [binary, "--mode", "json", "--no-session", "--provider", "local",
                 "--model", "test", "-e", str(FIXTURE),
                 "--tools", tools_for(scenario), "hello"],
                cwd=root, env=scenario_env(root, scenario), capture_output=True,
                text=True, timeout=90,
            )
        finally:
            server.shutdown()
            server.server_close()
        if process.returncode != 0:
            raise RuntimeError(f"JSON process failed ({process.returncode}): "
                               f"{process.stderr[:2000]}")
        frames = [json.loads(line) for line in process.stdout.splitlines() if line.strip()]
        observed = collect(frames, root)
        observed["lifecycle"] = ((root / "lifecycle").read_text().splitlines()
                                 if (root / "lifecycle").exists() else [])
        observed["target"] = (root / "target.txt").read_text()
        observed["sub"] = (root / "sub" / "target.txt").read_text() \
            if (root / "sub" / "target.txt").exists() else None

        if scenario == "alias-chain":
            mutations = ["write-relative", "edit-dot", "edit-absolute", "edit-symlink",
                         "edit-dotdot"]
            assert mutation_order(observed["ends"], mutations) == mutations, observed
            assert observed["target"] == "12345", observed
            assert all(not error for _, error, _ in observed["ends"]), observed
        elif scenario == "alias-mixed":
            assert observed["target"] == "ab", observed
            results = {call_id: (error, text) for call_id, error, text in observed["results"]}
            assert results["probe"] == (False, "ab"), observed
            assert results["script"][0] is False, observed
        elif scenario == "split-batches":
            assert observed["target"] == "three", observed
            assert observed["sub"] == "sub-two", observed
            assert all(not error for _, error, _ in observed["ends"]), observed
        elif scenario == "nested-alias":
            same_file = ["write", "script/1", "script/2"]
            assert mutation_order(observed["ends"], same_file) == same_file, observed
            assert observed["target"] == "n2", observed
            assert all(not error for _, error, _ in observed["ends"]), observed
        elif scenario == "prep-failure":
            results = [(call_id, error, text) for call_id, error, text in observed["results"]]
            assert [entry[0] for entry in results] == [
                "write-first", "write-invalid", "write-second"], observed
            assert results[0][1] is False and results[2] == ("write-second", False,
                                                             "Successfully wrote to target.txt")
            assert results[1][1] is True and "content" in results[1][2], observed
            assert observed["target"] == "second", observed
        elif scenario == "blocked-preparation":
            results = {call_id: (error, text) for call_id, error, text in observed["results"]}
            assert results["write-blocked"] == (True, "blocked by fixture"), observed
            assert results["edit"] == (False,
                                       "Successfully replaced 1 block(s) in link.txt."), observed
            assert observed["target"] == "edited", observed
        elif scenario == "hooks-transcript":
            assert observed["target"] == "c", observed
            assert all(text.startswith("hooked:") for _, error, text in observed["results"]
                       if not error), observed
            # Hook order for independent tools follows completion, so compare
            # the stages each call reports and the order of the same-file chain.
            stages, first = {}, {}
            for position, line in enumerate(observed["lifecycle"]):
                stage, call_id = line.split(":", 1)
                stages.setdefault(call_id, []).append(stage)
                first.setdefault(call_id, position)
            assert stages and all(entries == ["start", "result", "end"]
                                  for entries in stages.values()), observed
            observed["lifecycle"] = {
                "stages": stages,
                "chain": [name for name in sorted(first, key=first.get)
                          if name in {"write", "edit", "script/1"}],
            }
            observed.pop("ends")
        if "ends" in observed:
            # Same-file mutations end in queue order; siblings on other files
            # end whenever they finish, so compare those as a set.
            ends = [(call_id, error) for call_id, error, _ in observed["ends"]]
            same_file = [call_id for call_id, _ in ends
                         if call_id in FILTER[scenario]["queue"]]
            observed["ends"] = {"same_file": same_file, "all": sorted(ends)}
        return focus(observed, scenario)


def run_rpc(binary, scenario):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        prepare_root(root)
        turns = rpc_turns(root, scenario)
        server = start_provider(root, turns)
        process = subprocess.Popen(
            [binary, "--mode", "rpc", "--no-session", "--provider", "local",
             "--model", "test", "-e", str(FIXTURE), "--tools", tools_for(scenario)],
            cwd=root, env=scenario_env(root, scenario), stdin=subprocess.PIPE,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
        )
        output = queue.Queue()
        threading.Thread(target=lambda: [output.put(json.loads(line))
                                         for line in process.stdout], daemon=True).start()

        def send(message):
            process.stdin.write(json.dumps(message) + "\n")
            process.stdin.flush()

        frames, aborted = [], False
        try:
            send({"type": "prompt", "message": "go", "id": "prompt"})
            if scenario == "cancel-preparation":
                marker = root / "prep-probe"
                while True:
                    frame = output.get(timeout=30)
                    frames.append(frame)
                    if marker.exists():
                        break
                    if frame.get("type") == "agent_end":
                        raise RuntimeError("agent ended before the preparation barrier")
                send({"type": "abort", "id": "abort"})
            else:
                while True:
                    frame = output.get(timeout=30)
                    frames.append(frame)
                    if frame.get("type") == "tool_execution_update" \
                            and text_of(frame.get("partialResult", {}).get("content")) \
                            == "started:probe":
                        break
                    if frame.get("type") == "agent_end":
                        raise RuntimeError("agent ended before the probe started")
                send({"type": "abort", "id": "abort"})
            while not aborted:
                frame = output.get(timeout=30)
                frames.append(frame)
                if frame.get("id") == "abort":
                    assert frame.get("success") is True, frame
                    aborted = True
            while not any(frame.get("type") == "agent_end" for frame in frames):
                frames.append(output.get(timeout=30))
            after_index = len(frames)
            frames.clear()
            send({"type": "prompt", "message": "again", "id": "prompt-2"})
            while True:
                frame = output.get(timeout=30)
                frames.append(frame)
                if frame.get("type") == "agent_end":
                    break
        finally:
            process.stdin.close()
            process.wait(timeout=30)
            server.shutdown()
            server.server_close()
            stderr = process.stderr.read()
        if process.returncode != 0:
            raise RuntimeError(f"RPC process failed ({process.returncode}): {stderr[:2000]}")
        observed = collect(frames, root)
        assert after_index > 0
        observed["target"] = (root / "target.txt").read_text()
        observed["second_turn_wrote"] = observed["target"] == "after"
        if "ends" in observed:
            # Same-file mutations end in queue order; siblings on other files
            # end whenever they finish, so compare those as a set.
            ends = [(call_id, error) for call_id, error, _ in observed["ends"]]
            same_file = [call_id for call_id, _ in ends
                         if call_id in FILTER[scenario]["queue"]]
            observed["ends"] = {"same_file": same_file, "all": sorted(ends)}
        return focus(observed, scenario)


def run(binary, scenario):
    return run_json(binary, scenario) if scenario in JSON_SCENARIOS else run_rpc(binary, scenario)


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4) or (len(sys.argv) == 4 and sys.argv[3] not in SCENARIOS):
        sys.exit(__doc__)
    selected = [sys.argv[3]] if len(sys.argv) == 4 else list(SCENARIOS)
    differences = []
    for scenario in selected:
        reference = run(sys.argv[1], scenario)
        candidate = run(sys.argv[2], scenario)
        if reference != candidate:
            differences.append(scenario)
            print(f"Pi ({scenario}): {reference}")
            print(f"Rust ({scenario}): {candidate}")
        else:
            print(f"PASS {scenario}")
    if differences:
        sys.exit(f"Mutation queue scheduling differs: {', '.join(differences)}")
