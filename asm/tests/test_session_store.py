"""Session files: create, append, resume, continue, fork, list and migrate, checked through
build/session_driver and the Rust executable's RPC mode reading the same files."""
import fcntl
import json
import os
import re
import shutil

from support import ASM, RUST, same, Skip

DRIVER = f"{ASM}/build/session_driver"
ENV = {"PATH": "/usr/bin:/bin", "OPENAI_API_KEY": "sk-test"}
UUID = "01a2c74a-67c6-733c-8927-f3c0fe88cdf9"


def drive(case, commands, *flags, env=None, check=True):
    done = case.run(DRIVER, *flags, input="".join(c + "\n" for c in commands), env={**ENV, **(env or {})})
    if check:
        same(done.code, 0, f"driver {flags}: {done}")
    return done


def lines(case, commands, *flags, **options):
    return drive(case, commands, *flags, **options).out.decode().splitlines()


def rpc(case, requests, *flags, env=None):
    text = "".join(json.dumps({"id": str(i), **r}) + "\n" for i, r in enumerate(requests))
    done = case.rust("--mode", "rpc", *flags, input=text, env={**ENV, **(env or {})})
    answers = {}
    for line in done.out.decode().splitlines():
        value = json.loads(line)
        if value.get("type") == "response":
            answers[int(value["id"])] = value
    if len(answers) != len(requests):
        raise AssertionError(f"RPC {flags}: {done}")
    return [answers[i] for i in range(len(requests))]


def entry(kind, ident, parent, **fields):
    return {"type": kind, "id": ident, "parentId": parent, "timestamp": "2026-01-02T03:04:05.000Z", **fields}


def message(ident, parent, role, content, **more):
    body = {"role": role, "content": content, "timestamp": 1767323045000, **more}
    if role == "assistant":
        body = {"provider": "openai", "model": "gpt-5.5", "api": "openai-responses", "stopReason": "stop",
                "usage": {"input": 10, "output": 5, "cacheRead": 2, "cacheWrite": 1,
                          "cost": {"total": 0.25}}, **body}
    return entry("message", ident, parent, message=body)


def fixture(case, entries, version=3, name="s.jsonl", cwd=None, extra=b"", ident=UUID):
    header = {"type": "session", "version": version, "id": ident,
              "timestamp": "2026-01-02T03:04:05.000Z", "cwd": cwd or case.work}
    if version == 1:
        del header["version"]
    text = "".join(json.dumps(v, separators=(",", ":")) + "\n" for v in [header, *entries])
    return case.write(name, text.encode() + extra)


def rich():
    return [
        entry("model_change", "m0000001", None, provider="openai", modelId="gpt-5.5"),
        entry("thinking_level_change", "t0000001", "m0000001", thinkingLevel="high"),
        message("u0000001", "t0000001", "user", "first question"),
        message("a0000001", "u0000001", "assistant", [
            {"type": "thinking", "thinking": "hm"}, {"type": "text", "text": "answer"},
            {"type": "toolCall", "id": "c1", "name": "read", "arguments": {"path": "x"}}]),
        message("r0000001", "a0000001", "toolResult", [{"type": "text", "text": "data"}],
                toolCallId="c1", toolName="read", isError=False),
        message("a0000002", "r0000001", "assistant", [{"type": "text", "text": "done"}]),
        message("u0000002", "a0000002", "user", [{"type": "text", "text": "second"},
                                                 {"type": "image", "data": "aGk=", "mimeType": "image/png"}]),
        message("a0000003", "u0000002", "assistant", [{"type": "text", "text": "two"}]),
        entry("compaction", "k0000001", "a0000003", summary="what happened", firstKeptEntryId="u0000002",
              tokensBefore=999),
        entry("custom_message", "c0000001", "k0000001", customType="note", content="from an extension",
              display=True, details={"a": 1}),
        message("u0000003", "c0000001", "user", "after compaction"),
        entry("label", "l0000001", "u0000003", targetId="u0000001", label="start"),
        entry("session_info", "n0000001", "l0000001", name="A name"),
        # a second branch from the first answer, which ends up being the leaf
        entry("branch_summary", "b0000001", "a0000002", summary="went elsewhere", fromId="n0000001"),
        message("u0000004", "b0000001", "user", "other way"),
        entry("context_edit", "e0000001", "u0000004", targetId="a0000001", replacement=None)
        if False else entry("custom", "x0000001", "u0000004", customType="state", data={"n": 2}),
        message("a0000004", "x0000001", "assistant", [{"type": "text", "text": "ok"}]),
    ]


READS = [{"type": t} for t in ("get_entries", "get_messages", "get_session_stats", "get_fork_messages")]


def compare_reads(case, path, flags=()):
    ours = lines(case, ["entries", "leaf", "context", "stats", "forks"], "--session", path, *flags)
    theirs = rpc(case, READS, "--session", path, *flags)
    for t in theirs:
        same(t["success"], True, str(t))
    entries, context, stats, forks = (t["data"] for t in theirs)
    same(json.loads(ours[0]), entries["entries"], "entries")
    same(json.loads(ours[1]), entries["leafId"], "leaf")
    same(json.loads(ours[2]), context["messages"], "messages")
    stats.pop("contextUsage", None)
    same(json.loads(ours[3]), stats, "stats")
    same(json.loads(ours[4]), forks["messages"], "fork messages")


def test_read_rich_session(case):
    path = fixture(case, rich())
    compare_reads(case, path)


def test_read_compacted_branch(case):
    entries = rich()
    last = [e for e in entries if e["id"] == "n0000001"][0]
    entries.remove(last)
    entries.append(last)                # the leaf is on the compacted branch
    path = fixture(case, entries)
    compare_reads(case, path)


def test_read_context_edit(case):
    entries = [
        entry("model_change", "m0000001", None, provider="openai", modelId="gpt-5.5"),
        entry("thinking_level_change", "t0000001", "m0000001", thinkingLevel="low"),
        message("u0000001", "t0000001", "user", "q"),
        message("a0000001", "u0000001", "assistant", [{"type": "text", "text": "long"}]),
        entry("context_edit", "e0000001", "a0000001", targetId="a0000001",
              replacement={"role": "user", "content": "short", "timestamp": 3}),
        message("u0000002", "e0000001", "user", "next"),
    ]
    compare_reads(case, fixture(case, entries))


def test_read_damaged_session(case):
    path = fixture(case, rich()[:6], extra=b'not json\n{"type":"message","id":"zz"\n')
    shutil.copy(path, path + ".orig")
    compare_reads(case, path)


def test_read_old_versions(case):
    old = [
        {"type": "message", "timestamp": "2026-01-02T03:04:05.000Z",
         "message": {"role": "user", "content": "v1", "timestamp": 1}},
        {"type": "message", "timestamp": "2026-01-02T03:04:06.000Z",
         "message": {"role": "hookMessage", "content": "hook", "timestamp": 2}},
        {"type": "thinking_level_change", "timestamp": "2026-01-02T03:04:07.000Z", "thinkingLevel": "off"},
        {"type": "model_change", "timestamp": "2026-01-02T03:04:07.000Z", "provider": "openai",
         "modelId": "gpt-5.5"},
    ]
    for version in (1, 2):
        items = old if version == 1 else [
            {**e, "id": f"v000000{i}", "parentId": f"v000000{i - 1}" if i else None} for i, e in enumerate(old)]
        a = fixture(case, items, version=version, name=f"a{version}.jsonl")
        b = fixture(case, items, version=version, name=f"b{version}.jsonl")
        ours = lines(case, ["header", "entries", "context"], "--session", a)
        theirs = rpc(case, READS[:2], "--session", b)

        def plain(entries):             # version 1 gets new random ids
            names = {e["id"]: str(i) for i, e in enumerate(entries)}
            return [{**e, "id": names[e["id"]], "parentId": names.get(e["parentId"])} for e in entries]

        same(plain(json.loads(ours[1])), plain(theirs[0]["data"]["entries"]), f"v{version} entries")
        same(json.loads(ours[2]), theirs[1]["data"]["messages"], f"v{version} messages")
        same(json.loads(ours[0])["version"], 3, "version")
        # both rewrite the file
        same(json.loads(open(a).readline())["version"], 3, "rewritten")
        same(json.loads(open(b).readline())["version"], 3, "rewritten by Rust")


def test_create_and_resume(case):
    user = {"role": "user", "content": "hello from asm", "timestamp": 5}
    out = lines(case, ["file", "msg " + json.dumps(user), "setname Mine", "file"])
    path = out[0]
    assert os.path.isfile(path), out
    folder = os.path.dirname(path)
    same(os.path.basename(os.path.dirname(folder)), "sessions")
    same(os.path.basename(folder), "--" + case.work.strip("/").replace("/", "-") + "--")
    same(os.stat(path).st_mode & 0o777, 0o600, "session file mode")
    theirs = rpc(case, READS[:2], "--session", path)
    same(theirs[1]["data"]["messages"], [user])
    # --continue and --resume by id find it again
    for flags in (["--continue"], ["--session", out[0]]):
        same(lines(case, ["file", "name"], *flags), [path, "Mine"], str(flags))
    ident = json.loads(open(path).readline())["id"]
    same(lines(case, ["id"], "--session", ident[:8]), [ident])


def test_rust_session_continues_here(case):
    answer = rpc(case, [{"type": "set_session_name", "name": "made by Rust"}, {"type": "get_state"}])
    path = answer[1]["data"].get("sessionFile")
    if not path or not os.path.exists(path):
        # Typo writes the file with the first message
        path = fixture(case, rich()[:4])
    lines(case, ["msg " + json.dumps({"role": "user", "content": "more", "timestamp": 9})], "--session", path)
    compare_reads(case, path)


def test_navigate_and_append(case):
    path = fixture(case, rich())
    out = lines(case, ["navigate a0000002", "leaf", "msg " + json.dumps(
        {"role": "user", "content": "branch here", "timestamp": 7}), "context", "navigate nope"],
        "--session", path)
    same(out[0], "ok")
    same(json.loads(out[1]), "a0000002")
    same(json.loads(out[3])[-1]["content"], "branch here")
    assert out[4].startswith("error: "), out
    compare_reads(case, path)


def same_tree(ours, theirs, what):
    """The same entries but for the random ids of rebuilt labels, and the thinking level the
    Rust agent records when it opens the new session."""
    theirs = theirs[:len(ours)]
    known = {e["id"] for e in rich()}

    def plain(entries):
        return [{**e, "id": e["id"] if e["id"] in known else "new",
                 "parentId": e["parentId"] if e["parentId"] in known | {None} else "new"} for e in entries]

    same(plain(ours), plain(theirs), what)


def test_fork_and_clone(case):
    path = fixture(case, rich())
    twin = fixture(case, rich(), name="twin.jsonl", ident="01a2c74a-67c6-733c-8927-f3c0fe88cdf0")
    for fork_at in ["u0000001", "u0000002", "u0000003", "u0000004"]:
        ours = lines(case, [f"fork {fork_at}", "entries", "header", "file"], "--session", path)
        theirs = rpc(case, [{"type": "fork", "entryId": fork_at}, READS[0], {"type": "get_state"}],
                     "--session", twin)
        same(ours[0], theirs[0]["data"]["text"], "forked text")
        same_tree(json.loads(ours[1]), theirs[1]["data"]["entries"], f"after forking at {fork_at}")
        same(json.loads(ours[2])["parentSession"], path, "parent")
    ours = lines(case, ["clone", "entries"], "--session", path)
    theirs = rpc(case, [{"type": "clone"}, READS[0]], "--session", twin)
    same(ours[0], "ok")
    same_tree(json.loads(ours[1]), theirs[1]["data"]["entries"], "after cloning")


def test_fork_flag(case):
    path = fixture(case, rich())
    out = lines(case, ["entries", "header", "file"], "--fork", path)
    header = json.loads(out[1])
    same(header["parentSession"], path)
    assert out[2] != path and os.path.isfile(out[2]), out
    theirs = rpc(case, READS[:1], "--session", path)
    same(json.loads(out[0]), theirs[0]["data"]["entries"], "forked entries")


def test_new_and_switch(case):
    path = fixture(case, rich())
    out = lines(case, ["new", "entries", f"switch {path}", "leaf", f"new {path}", "header"], "--session", path)
    same(out[:4], ["ok", "[]", "ok", '"a0000004"'])
    same(json.loads(out[5])["parentSession"], path)


def test_no_session(case):
    out = lines(case, ["file", "msg " + json.dumps({"role": "user", "content": "x", "timestamp": 1}),
                       "entries"], "--no-session")
    same(out[0], "")
    same(len(json.loads(out[2])), 1)
    assert not os.path.exists(f"{case.home}/.typo/agent/sessions"), "a file was written"


def test_session_dir_and_id(case):
    out = lines(case, ["file", "msg " + json.dumps({"role": "user", "content": "x", "timestamp": 1}), "id"],
                "--session-dir", case.path("kept"), "--session-id", "my-id")
    same(os.path.dirname(out[0]), case.path("kept"))
    same(out[2], "my-id")
    case.write("../home/.typo/agent/settings.json", json.dumps({"sessionDir": case.path("set")}))
    out = lines(case, ["file"])
    same(os.path.dirname(out[0]), case.path("set"))


def test_selector_errors(case):
    # the same words and exit code as the Rust executable
    fixture(case, rich())
    for flags in (["--session", "nope"], ["--fork", "nope"], ["--session-id", "../x"]):
        a = case.typo(*flags, "-p", "hi", env=ENV)
        b = case.rust(*flags, "-p", "hi", env=ENV)
        same((a.code, a.out, a.err), (b.code, b.out, b.err), str(flags))
    bad = case.write("bad.jsonl", "not a session\n")
    a = case.typo("--session", bad, "-p", "hi", env=ENV)
    b = case.rust("--session", bad, "-p", "hi", env=ENV)
    same((a.code, a.err), (b.code, b.err), "not a session")
    same(open(bad).read(), "not a session\n", "left alone")


def test_resume_needs_terminal(case):
    a = case.typo("--resume", env=ENV)
    b = case.rust("--resume", env=ENV)
    same((a.code, a.out, a.err), (b.code, b.out, b.err))


def test_model_choice(case):
    cases = [
        [], ["--model", "gpt-5.5"], ["--model", "openai/gpt-5.5:low"], ["--model", "sonnet"],
        ["--provider", "anthropic", "--model", "opus"], ["--model", "groq/custom-thing"],
        ["--provider", "openai", "--model", "brand-new:high"], ["--models", "groq/*"],
        ["--models", "nothing*,anthropic/*haiku*"], ["--model", "gpt-oss-120b"],
        ["--model", "OPUS"], ["--model", "openai/gpt"],
    ]
    env = {**ENV, "ANTHROPIC_API_KEY": "x", "GROQ_API_KEY": "y"}
    for flags in cases:
        ours = drive(case, ["model"], "--no-session", *flags, env=env)
        theirs = rpc(case, [{"type": "get_state"}], "--no-session", *flags, env=env)[0]["data"]["model"]
        name = ours.out.decode().split(" ")[0].strip()
        same(name, f"{theirs['provider']}/{theirs['id']}", str(flags))


def test_model_errors(case):
    for flags in (["--model", "no-such-model-zz"], ["--provider", "nope", "--model", "x"],
                  ["--provider", "openai"], ["--model", "gpt-oss-120b"]):
        a = drive(case, ["model"], "--no-session", *flags, check=False)
        b = case.rust("--mode", "rpc", "--no-session", *flags, env=ENV)
        if b.code == 0:
            continue
        wanted = b.err.decode().strip().removeprefix("Error: ")
        same(a.out.decode().strip().removeprefix("error: ").removeprefix("Error: "), wanted, str(flags))


def test_resume_restores_model(case):
    path = fixture(case, [
        entry("model_change", "m0000001", None, provider="openai", modelId="gpt-5.4"),
        message("u0000001", "m0000001", "user", "q"),
    ])
    same(lines(case, ["model"], "--session", path)[0], "openai/gpt-5.4")


def test_request_sign_in(case):
    agent = lambda name, value: case.write(f"../home/.typo/agent/{name}", json.dumps(value))
    agent("models.json", {"providers": {"mine": {
        "baseUrl": "http://127.0.0.1:1/v1", "api": "openai-completions", "apiKey": "!printf from-command",
        "authHeader": True, "headers": {"X-A": "$HV"},
        "models": [{"id": "m1", "headers": {"x-a": "over"}}, {"id": "m2"}]}}})
    out = lines(case, ["auth"], "--no-session", "--model", "mine/m1", env={"HV": "v"})
    same(out, ['from-command {"x-a":"over","Authorization":"Bearer from-command"}  0'])
    out = lines(case, ["auth"], "--no-session", "--model", "mine/m2", "--api-key", "flag-key", env={"HV": "v"})
    same(out, ['flag-key {"X-A":"v","Authorization":"Bearer flag-key"}  0'])
    agent("auth.json", {"openai": {"type": "api_key", "key": "${K}-x", "env": {"K": "stored"}}})
    same(lines(case, ["auth"], "--no-session", "--model", "openai/gpt-5.5"), ["stored-x null  0"])


def test_fork_rebuilds_labels(case):
    """Labels set, changed, removed and set again, on kept and dropped entries, and a
    compaction whose first kept entry was a label."""
    def label(ident, parent, target, text=None):
        extra = {} if text is None else {"label": text}
        return entry("label", ident, parent, targetId=target, **extra)

    entries = [
        entry("model_change", "m0000001", None, provider="openai", modelId="gpt-5.5"),
        entry("thinking_level_change", "t0000001", "m0000001", thinkingLevel="high"),
        message("u0000001", "t0000001", "user", "one"),
        label("l0000001", "u0000001", "u0000001", "first"),
        label("l0000002", "l0000001", "t0000001", "second"),
        label("l0000003", "l0000002", "u0000001", "first again"),
        label("l0000004", "l0000003", "t0000001"),
        label("l0000005", "l0000004", "m0000001", "third"),
        label("l0000006", "l0000005", "t0000001", "second again"),
        message("a0000001", "l0000006", "assistant", [{"type": "text", "text": "x"}]),
        entry("compaction", "k0000001", "a0000001", summary="s", firstKeptEntryId="l0000006",
              tokensBefore=1),
        message("u0000002", "k0000001", "user", "two"),
    ]
    path = fixture(case, entries)
    twin = fixture(case, entries, name="twin.jsonl", ident="01a2c74a-67c6-733c-8927-f3c0fe88cdf0")
    ours = lines(case, ["fork u0000002", "entries"], "--session", path)
    theirs = rpc(case, [{"type": "fork", "entryId": "u0000002"}, READS[0]], "--session", twin)
    mine = json.loads(ours[1])
    ids = {e["id"] for e in entries}

    def plain(items):
        order = {}
        for e in items:
            if e["id"] not in ids:
                order[e["id"]] = f"new{len(order)}"
        return [{**e, "id": order.get(e["id"], e["id"]), "parentId": order.get(e["parentId"], e["parentId"])}
                for e in items]

    same(plain(mine), plain(theirs[1]["data"]["entries"][:len(mine)]), "entries with labels")
    same([e["label"] for e in mine if e["type"] == "label"],
         ["first again", "third", "second again"], "surviving labels")


def test_busy_session_is_not_written(case):
    """The lock file of a session has the name the Rust executable gives it (seen with strace),
    and while another process holds it nothing is added."""
    if not shutil.which("strace"):
        raise Skip("strace is not installed")
    path = fixture(case, rich())
    case.run("strace", "-f", "-e", "trace=openat", "-o", case.path("trace"), RUST, "--mode", "rpc",
             "--session", path, input='{"id":"1","type":"set_session_name","name":"z"}\n', env=ENV)
    names = set(re.findall(r'"([^"]*/working/[0-9a-f]{16})"', open(case.path("trace")).read()))
    same(len(names), 1, f"lock names {names}")
    lock = names.pop()
    os.makedirs(os.path.dirname(lock), exist_ok=True)
    before = open(path, "rb").read()
    with open(lock, "w") as held:
        fcntl.flock(held, fcntl.LOCK_EX)
        more = json.dumps({"role": "user", "content": "x", "timestamp": 1})
        out = lines(case, ["msg " + more], "--session", path)
        assert out[0].startswith("error: Another Typo is still working in this session."), out
        # closing is not enough: a process just forked by a parallel test may still have the file
        fcntl.flock(held, fcntl.LOCK_UN)
    same(open(path, "rb").read(), before, "the file")
    lines(case, ["msg " + more], "--session", path)
    assert open(path, "rb").read() != before


def test_old_layouts_are_migrated(case):
    """oauth.json and settings.json apiKeys move into auth.json, and session files written
    into the agent folder move to their project's folder, as the Rust executable moves them."""
    results = []
    for run in (lambda: case.typo("--list-models", env=ENV), lambda: case.rust("--list-models", env=ENV)):
        shutil.rmtree(f"{case.home}/.typo", ignore_errors=True)
        agent = f"{case.home}/.typo/agent"
        os.makedirs(agent)
        files = {
            "oauth.json": {"xai": {"access": "a", "refresh": "r", "expires": 1}},
            "settings.json": {"theme": "dark", "apiKeys": {"groq": "g-key", "xai": "ignored", "n": 1}},
        }
        for name, value in files.items():
            with open(f"{agent}/{name}", "w") as out:
                json.dump(value, out)
        fixture(case, rich()[:3], name="../home/.typo/agent/old.jsonl")
        done = run()
        same(done.code, 0, str(done))
        found = {}
        for folder, _, names in os.walk(agent):
            for name in names:
                path = os.path.join(folder, name)
                if not name.endswith(".lock"):
                    found[os.path.relpath(path, agent)] = open(path, "rb").read()
        results.append(found)
    ours, theirs = results
    same(sorted(ours), sorted(theirs), "files")
    for name in ours:
        if name.endswith(".json") or name.endswith(".migrated"):
            same(json.loads(ours[name] or b"null"), json.loads(theirs[name] or b"null"), name)
        else:
            same(ours[name], theirs[name], name)
