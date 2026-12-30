"""`typo workflow`: both programs on the same files."""
import json
import os
import shutil

from support import RUST, TYPO, Skip, same


def both(case, *arguments, files=(), env=None):
    """Run both programs in the same home and folder, made afresh from `files` for each."""
    if not os.path.exists(RUST):
        raise Skip(f"no Rust reference at {RUST}")
    got = []
    for program in (RUST, TYPO):
        for folder in (case.home, case.work):
            shutil.rmtree(folder, ignore_errors=True)
            os.mkdir(folder)
        for name, content in files:
            path = f"{case.root}/{name}"
            os.makedirs(os.path.dirname(path), exist_ok=True)
            if isinstance(content, tuple):
                os.symlink(content[0], path)
                continue
            with open(path, "w") as file:
                file.write(content if isinstance(content, str) else json.dumps(content, ensure_ascii=False))
        done = case.run(program, "workflow", *arguments, env=env)
        left = sorted(os.path.relpath(f"{d}/{f}", case.root) for d, _, fs in os.walk(case.root) for f in fs)
        got.append((done.code, done.out, done.err, left))
    what = f"workflow {' '.join(arguments)}"
    for at, part in enumerate(("exit code", "stdout", "stderr", "files")):
        same(got[1][at], got[0][at], f"{what}: {part}")
    return got[1]


GLOBAL = "home/.typo/agent/workflows"
PROJECT = "work/.pi/workflows"
RUNS = "home/.typo/agent/workflow-runs"


def step(id, prompt="do it", **more):
    return {"id": id, "prompt": prompt, **more}


FULL = {
    "name": "full", "description": "  Everything at once ☃ ",
    "inputs": {"topic": {"description": "what", "default": "x", "required": False}, "count": {"default": 3},
               "flag": {"default": True}, "plain": "just a text", "none": {}, "odd": 7},
    "steps": [
        step("a", "first {{inputs.topic}} and more\nsecond line", agent="scout", model="m1", role="r", provider="p",
             thinking="low", tools=["read", " grep ", ""], readOnly=True),
        step("b", "after {{steps.a}} {{steps.a.output}} {{steps.a.status}}", dependsOn=["a"], onError="CONTINUE"),
        step("c", "é" * 100, depends_on=["b"], agent="  ", read_only=False),
        step("d", "{{ x {{steps.a}} }}", dependsOn=["c", "b"], model="only-model"),
    ],
}


def test_list_and_show(case):
    both(case, "list")
    both(case)
    files = [(f"{GLOBAL}/full.json", FULL), (f"{GLOBAL}/zz.json", {"name": "aaa", "steps": [step("s")]}),
             (f"{GLOBAL}/broken.json", "{"), (f"{GLOBAL}/note.txt", "x"), (f"{GLOBAL}/.json", "x"),
             (f"{PROJECT}/proj.json", {"name": "proj", "inputs": [{"name": "i", "description": "d", "default": 2.5}],
                                       "steps": [step("s", task="ignored")]}),
             (f"{PROJECT}/build.json", {"name": "build", "steps": [step("s")]}),
             (f"{GLOBAL}/bom.json", "\ufeff" + json.dumps({"name": "bom", "steps": [{"id": "t", "task": "via task"}]}))]
    out = both(case, "list", files=files)[1]
    assert b"full [global]" in out and b"proj [project]" in out
    for name in ("full", "proj", "aaa", "bom", "broken", "build", "zz", "missing", "bad name", ""):
        both(case, "show", name, files=files)
    both(case, "show", files=files)
    both(case, "ls", files=files)


BAD = [
    [], {"name": "x y", "steps": []}, {"steps": [step("a")]}, {"name": "w"}, {"name": "w", "steps": []},
    {"name": "w", "steps": {}}, {"name": "w", "steps": [1]}, {"name": "w", "steps": [{"prompt": "p"}]},
    {"name": "w", "steps": [step("a b")]}, {"name": "w", "steps": [{"id": "a", "prompt": "  "}]},
    {"name": "w", "steps": [step("a"), step("a")]}, {"name": "w", "steps": [step("a", dependsOn=["a"])]},
    {"name": "w", "steps": [step("a", dependsOn=["no"])]}, {"name": "w", "steps": [step("a", dependsOn="b")]},
    {"name": "w", "steps": [step("a", dependsOn=[1])]},
    {"name": "w", "steps": [step("a", dependsOn=["b"]), step("b", dependsOn=["a"])]},
    {"name": "w", "steps": [step("a"), step("b", "see {{steps.a}}")]},
    {"name": "w", "steps": [step("a", "see {{steps.zzz.status}}")]},
    {"name": "w", "steps": [step("a", readOnly="true")]}, {"name": "w", "steps": [step("a", read_only=1)]},
    {"name": "w", "steps": [step("a", tools="read")]}, {"name": "w", "steps": [step("a", tools=[1])]},
    {"name": "w", "steps": [step("a", onError="Retry")]},
    {"name": "w", "inputs": {"a b": "x"}, "steps": [step("a")]}, {"name": "w", "inputs": [{}], "steps": [step("a")]},
    {"name": "w", "inputs": {"a": {"default": []}}, "steps": [step("a")]},
]


def test_refused_files(case):
    for spec in BAD:
        both(case, "show", "w", files=[(f"{GLOBAL}/w.json", spec)])
    # a broken project file hides the global workflow of the name
    both(case, "show", "w", files=[(f"{GLOBAL}/w.json", {"name": "w", "steps": [step("a")]}), (f"{PROJECT}/w.json", [])])


def test_long_chain(case):
    steps = [step(f"s{i}", "{{steps.s0}}" if i else "go", **({"dependsOn": [f"s{i - 1}"]} if i else {}))
             for i in range(300)]
    both(case, "show", "w", files=[(f"{GLOBAL}/w.json", {"name": "w", "steps": steps})])


def test_runs(case):
    run = lambda id, at, **more: {
        "runId": id, "workflow": "full", "status": "completed", "inputs": {"z": "1", "a": "2", "n": 3},
        "steps": [
            {"id": "a", "status": "completed", "output": "line one\x1b[31m red\x1b[0m\r\nline two"},
            {"id": "b", "status": "failed", "error": "boom", "output": "kept", "handle": "h"},
            {"id": "c", "status": "running", "output": "é" * 200}, {"id": "d", "status": "skipped"},
            {"id": "e"}, {}],
        "createdAt": 1, "updatedAt": at, **more}
    files = [(f"{RUNS}/one.json", run("one", 5)), (f"{RUNS}/two.json", run("other", 9)),
             (f"{RUNS}/three.json", {"workflow": "x"}), (f"{RUNS}/four.json", "not json"),
             (f"{RUNS}/five.json", {"runId": "five", "workflow": "w"})]
    both(case, "runs")
    both(case, "runs", files=files)
    for id in ("one", "two", "five", "nothing", "bad id"):
        both(case, "status", id, files=files)
    both(case, "status")
    both(case, "runs", files=[(f"{RUNS}/r{i:02}.json", run(f"r{i:02}", i)) for i in range(25)])


def test_delete(case):
    files = [(f"{GLOBAL}/g.json", {"name": "g", "steps": [step("a")]}),
             (f"{GLOBAL}/other-file.json", {"name": "named", "steps": [step("a")]}),
             (f"{GLOBAL}/broken.json", "{"),
             (f"{PROJECT}/p.json", {"name": "p", "steps": [step("a")]})]
    for arguments in (["g"], ["named"], ["broken"], ["p"], ["p", "--project"], ["p", "-p"], ["g", "--project"],
                      ["nothing"], ["build"], ["a/b"], []):
        both(case, "delete", *arguments, files=files)
    both(case, "rm", "g", files=files)


def test_words(case):
    both(case, "help")
    both(case, "--help")
    both(case, "nonsense")
