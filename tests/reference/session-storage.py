#!/usr/bin/env python3
"""Session storage parity differential (assignment B2).

Usage: python3 tests/reference/session-storage.py /path/to/pi-v1.0.0 /path/to/pi-port

Compares observable session-file behavior without contacting a provider:
Empty-prompt replay triggers startup and session migrations. Export skips startup
migrations. Each binary is checked against the same expected files and fields.

Concrete upstream case mapping (pinned tree /tmp/pi-v100-tag-current):
- session-manager/migration.test.ts: v1 gains 8-hex linked ids; v2 is
  idempotent -> cases v1-migration, v2-idempotent below.
- session-manager/file-operations.test.ts loadEntriesFromFile: malformed
  an unterminated record gains a newline -> case unterminated.
- session-manager/file-operations.test.ts corrupted files: empty file is
  initialized, non-empty invalid file throws
  "Session file is not a valid pi session: <path>" and is preserved
  -> cases empty-file, invalid-header.
- migrations.ts migrateSessionsFromAgentRoot + Rust
  startup_moves_legacy_agent_root_sessions_into_their_project:
  legacy agent-root JSONL moves to sessions/--<encoded-cwd>--/, collisions
  and malformed/unrelated files stay -> case agent-root-migration
  (triggered via an empty replay; --export bypasses migrations in both).
- session-export.ts serializeSessionBranch / export HTML: active branch,
  leaf and entry payloads survive -> case html-export.
Platform notes: on Windows the legacy agent-root migration creates the encoded
project directory and leaves the source transcript in place.
"""
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

FAILURES = []


def run(binary, cwd, args, env_extra):
    inherited = ("PATH", "SystemRoot", "ComSpec", "PATHEXT", "TEMP", "TMP", "TMPDIR",
                 "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "WINDIR", "LANG")
    env = {key: os.environ[key] for key in inherited if key in os.environ}
    env.update(env_extra)
    proc = subprocess.run(
        [binary, *args], cwd=cwd, env=env, stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8", errors="replace", timeout=30
    )
    return proc


def parse_jsonl(path):
    entries = []
    data = Path(path).read_text(encoding="utf-8")
    if not data:
        return entries
    for line in data.removesuffix("\n").split("\n"):
        try:
            entries.append(json.loads(line))
        except json.JSONDecodeError:
            entries.append({"__malformed__": line})
    return entries


def check(name, condition, detail=""):
    print(f"{'PASS' if condition else 'FAIL'} {name} {detail}")
    if not condition:
        FAILURES.append(name)


def base_env(root):
    return {
        "HOME": str(root),
        "USERPROFILE": str(root),
        "APPDATA": str(root / "roaming"),
        "LOCALAPPDATA": str(root / "local"),
        "PI_OFFLINE": "1",
        "PI_CODING_AGENT_DIR": str(root / "agent"),
        "OPENROUTER_API_KEY": "fake",
    }


def write(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)


HEADER = {"type": "session", "version": 3, "id": "tree"}
BRANCH = [
    {"type": "message", "id": "a", "parentId": None,
     "message": {"role": "user", "content": "start"}},
    {"type": "message", "id": "b", "parentId": "a",
     "message": {"role": "user", "content": "other branch"}},
    {"type": "message", "id": "c", "parentId": "a",
     "message": {"role": "assistant", "content": [{"type": "text", "text": "active answer"}], "stopReason": "stop"}},
]


def case_replay(binary, root, label, rows):
    proj = root / label
    proj.mkdir(parents=True)
    write(proj / "s.jsonl", "".join(json.dumps(row) + "\n" for row in rows))
    proc = run(binary, proj, ["--session", "s.jsonl"], base_env(proj))
    return proc, parse_jsonl(proj / "s.jsonl")


def case_extension_branch(binary, root, label):
    project = root / "extension-branch"
    project.mkdir()
    # The last row selects the leaf. Its parent appears earlier, but that
    # parent's own parent is recorded later in this imported transcript.
    entries = [
        {"type": "custom", "id": entry_id, "parentId": parent, "customType": "fixture"}
        for entry_id, parent in [
            ("a", None), ("c", "b"), ("b", "a"), ("sibling", "b"),
            ("sibling", "a"), ("orphan", "absent"), ("d", "c")
        ]
    ]
    entries[0] = dict(BRANCH[0])
    entries[1] = dict(BRANCH[2], parentId="b")
    write(project / "tree.jsonl", "\n".join(json.dumps(v) for v in [dict(HEADER, cwd=str(project)), *entries]) + "\n")
    write(project / "branch.mjs", """
import {writeFileSync} from "node:fs";
export default pi => pi.on("session_start", (_, ctx) => {
    const sm = ctx.sessionManager;
    const ids = branch => branch.map(entry => entry.id);
    const active = ids(sm.getBranch());
    const roots = sm.getTree();
    const root = roots.find(node => node.entry.id === "a");
    const b = root.children.find(node => node.entry.id === "b");
    writeFileSync("branches.json", JSON.stringify({
        activeStartsWith:active.slice(0, 4), activeEndsAtLeaf:active.at(-1) === sm.getLeafId(),
        leaf:ids(sm.getBranch("d")), explicit:ids(sm.getBranch("c")), root:ids(sm.getBranch("a")),
        sibling:ids(sm.getBranch("sibling")), missing:ids(sm.getBranch("unknown")),
        siblingParent:sm.getEntry("sibling")?.parentId, missingEntry:sm.getEntry("unknown") === undefined,
        userMessage:sm.getEntry("a")?.message, assistantMessage:sm.getEntry("c")?.message,
        roots:roots.map(node => node.entry.id),
        rootChildren:root.children.map(node => node.entry.id),
        bChildren:b.children.map(node => node.entry.id),
        sharedNode:b.children.find(node => node.entry.id === "sibling") ===
            root.children.find(node => node.entry.id === "sibling"),
        nullSelectsActive:JSON.stringify(ids(sm.getBranch(null))) === JSON.stringify(active),
    }));
});
""")
    run(binary, project, ["--offline", "--mode", "rpc", "--session", "tree.jsonl", "-e", "./branch.mjs"], base_env(project))
    observed = json.loads((project / "branches.json").read_text())
    expected = {"activeStartsWith": ["a", "b", "c", "d"], "activeEndsAtLeaf": True,
                "leaf": ["a", "b", "c", "d"], "explicit": ["a", "b", "c"], "root": ["a"],
                "sibling": ["a", "sibling"], "missing": [], "siblingParent": "a",
                "userMessage": BRANCH[0]["message"], "assistantMessage": BRANCH[2]["message"],
                "roots": ["a", "orphan"], "rootChildren": ["b", "sibling"],
                "bChildren": ["c", "sibling"], "sharedNode": True,
                "missingEntry": True, "nullSelectsActive": True}
    check(f"{label} extension branch paths", observed == expected, str(observed))


def case_notice_streams(binary, root, label):
    expected = [f"Migrated {scope} commands/ → prompts/" for scope in ["Global", "Project"]]
    for mode, args in [("text", ["-p"]), ("json", ["--mode", "json"]), ("rpc", ["--mode", "rpc"])]:
        proj = root / mode
        for base in [proj / "agent", proj / ".pi"]:
            write(base / "commands" / "legacy.md", "template\n")
        proc = run(binary, proj, [*args, "--no-session"], base_env(proj))
        check(f"{label} {mode} migration notices", proc.returncode == 0
              and proc.stdout.splitlines()[:2] == expected and "Migrated" not in proc.stderr,
              repr((proc.stdout[:150], proc.stderr[:150])))


def main():
    pi, rust = (str(Path(arg).resolve(strict=True)) for arg in sys.argv[1:])
    for label, binary in [("pi", pi), ("rust", rust)]:
        root = Path(tempfile.mkdtemp(prefix=f"session-storage-{label}-")).resolve()
        try:
            # v1 migration: ids minted, linked, hookMessage -> custom, version 3.
            header = dict(HEADER, id="sess-1", cwd=str(root), timestamp="2025-01-01T00:00:00Z")
            user = {"type": "message", "timestamp": "2025-01-01T00:00:01Z",
                    "message": {"role": "user", "content": "hi", "timestamp": 1}}
            assistant = {"type": "message", "timestamp": "2025-01-01T00:00:02Z", "message": {
                "role": "assistant", "content": [{"type": "text", "text": "hello"}],
                "api": "test", "provider": "test", "model": "test", "stopReason": "stop",
                "usage": {"input": 1, "output": 1, "cacheRead": 0, "cacheWrite": 0}, "timestamp": 2}}
            hook = {"type": "message", "message": {"role": "hookMessage", "content": "hook context"}}
            compact = {"type": "compaction", "summary": "history", "firstKeptEntryIndex": 2}
            del header["version"]
            v1 = [header, user, assistant, hook, compact]
            proc, entries = case_replay(binary, root, "v1", v1)
            ids = [e.get("id") for e in entries[1:5]]
            check(f"{label} v1 exit", proc.returncode == 0, proc.stderr[:200])
            check(f"{label} v1 version", entries[0].get("version") == 3)
            check(f"{label} v1 ids", len(ids) == 4 and len(set(ids)) == 4
                  and all(isinstance(i, str) and re.fullmatch("[0-9a-f]{8}", i) for i in ids), str(ids))
            check(f"{label} v1 linkage", [e.get("parentId", "<absent>") for e in entries[1:5]] == [None, *ids[:3]])
            check(f"{label} v1 compaction", "firstKeptEntryIndex" not in entries[4]
                  and entries[4].get("firstKeptEntryId") == ids[1])
            check(f"{label} v1 hook role", entries[3]["message"]["role"] == "custom")

            # v2 migration preserves upstream's pre-existing id and parentId fields.
            v2 = [dict(header, version=2), dict(user, id="abc12345", parentId=None),
                  dict(assistant, id="def67890", parentId="abc12345"),
                  dict(hook, id="00000001", parentId="def67890")]
            proc, entries = case_replay(binary, root, "v2", v2)
            check(f"{label} v2 exit", proc.returncode == 0, proc.stderr[:200])
            check(f"{label} v2 version", entries[0].get("version") == 3)
            check(f"{label} v2 preserved messages and links", entries[1:3] == v2[1:3])
            check(f"{label} v2 role", entries[3]["message"]["role"] == "custom")
            proj = root / "v2"
            proc = run(binary, proj, ["--session", "s.jsonl"], base_env(proj))
            check(f"{label} v2 stable on reopen", proc.returncode == 0 and
                  parse_jsonl(proj / "s.jsonl")[:4] == entries[:4])

            # Invalid non-empty file: upstream error text, bytes preserved.
            proj = root / "invalid"; proj.mkdir()
            raw_invalid = '{"type":"event","data":"not a session"}\n'
            write(proj / "bad.jsonl", raw_invalid)
            proc = run(binary, proj, ["--session", "bad.jsonl"], base_env(proj))
            check(f"{label} invalid exit", proc.returncode != 0)
            check(f"{label} invalid preserved", (proj / "bad.jsonl").read_text() == raw_invalid)
            # Rust asserts the exact upstream message; Pi's CLI may wrap it.
            if label == "rust":
                check(f"{label} invalid message",
                      f"Session file is not a valid pi session: {(proj / 'bad.jsonl').resolve()}" in proc.stderr,
                      proc.stderr[:300])

            # Empty file: initialized with a v3 header, same id on reopen.
            proj = root / "empty"; proj.mkdir()
            write(proj / "e.jsonl", "")
            proc = run(binary, proj, ["--session", "e.jsonl"], base_env(proj))
            entries = parse_jsonl(proj / "e.jsonl")
            check(f"{label} empty init", proc.returncode == 0 and entries
                  and entries[0].get("type") == "session" and entries[0].get("version") == 3)

            # Unterminated final record gains a newline on load.
            proj = root / "unterminated"; proj.mkdir()
            lines = [json.dumps(dict(HEADER, cwd=str(proj))), json.dumps(BRANCH[0]), json.dumps(BRANCH[2])]
            raw_unterminated = "\n".join(lines)
            write(proj / "u.jsonl", raw_unterminated)
            proc = run(binary, proj, ["--session", "u.jsonl"], base_env(proj))
            check(f"{label} unterminated stdout", proc.stdout == "active answer\n", repr(proc.stdout))
            check(f"{label} unterminated newline",
                  (proj / "u.jsonl").read_text().startswith(raw_unterminated + "\n"))

            case_extension_branch(binary, root, label)
            case_notice_streams(binary, root, label)

            # HTML export preserves branch entries and leaf.
            proj = root / "export"; proj.mkdir()
            raw_export = "\n".join([json.dumps(dict(HEADER, cwd=str(proj)))] + [json.dumps(e) for e in BRANCH]) + "\n"
            write(proj / "tree.jsonl", raw_export)
            proc = run(binary, proj, ["--export", "tree.jsonl"], base_env(proj))
            check(f"{label} export exit", proc.returncode == 0, proc.stderr[:200])
            check(f"{label} export source preserved", (proj / "tree.jsonl").read_text() == raw_export)

            proj = root / "agentroot"
            proj.mkdir()
            agent = proj / "agent"
            cwd = str(proj.resolve())
            encoded = "--" + re.sub(r"[/\\:]", "-", re.sub(r"^[/\\]", "", cwd)) + "--"
            directory = agent / "sessions" / encoded
            legacy = json.dumps(dict(HEADER, id="legacy-session", cwd=cwd)) + "\n"
            write(agent / "legacy.jsonl", legacy)
            collision = json.dumps(dict(HEADER, cwd=cwd + "-collision")) + "\n"
            destination = directory.with_name(encoded[:-2] + "-collision--") / "collision.jsonl"
            write(agent / "collision.jsonl", collision)
            write(destination, "existing destination\n")
            unrelated = '{"type":"record"}\n'
            write(agent / "unrelated.jsonl", unrelated)
            write(proj / "trigger.jsonl", "".join(json.dumps(row) + "\n" for row in [dict(HEADER, cwd=cwd), *BRANCH]))
            for base in [agent, proj / ".pi"]:
                write(base / "commands" / "legacy.md", "legacy template\n")
            proc = run(binary, proj, ["--export", "trigger.jsonl"], base_env(proj))
            check(f"{label} export skips startup migrations", proc.returncode == 0
                  and (agent / "legacy.jsonl").is_file()
                  and all((base / "commands" / "legacy.md").is_file() for base in [agent, proj / ".pi"]))
            proc = run(binary, proj, ["--session", "trigger.jsonl"], base_env(proj))
            check(f"{label} startup exit", proc.returncode == 0, proc.stderr[:300])
            original, moved = agent / "legacy.jsonl", directory / "legacy.jsonl"
            expected, absent = (original, moved) if os.name == "nt" else (moved, original)
            check(f"{label} agent-root legacy destination", directory.is_dir() and expected.is_file()
                  and expected.read_text() == legacy and not absent.exists())
            check(f"{label} agent-root preserves collision", destination.read_text()
                  == "existing destination\n" and (agent / "collision.jsonl").read_text() == collision)
            check(f"{label} agent-root unrelated kept", (agent / "unrelated.jsonl").read_text() == unrelated)
            for base in [agent, proj / ".pi"]:
                check(f"{label} migrated prompts at {base.name}", (base / "prompts" / "legacy.md").is_file()
                      and (base / "prompts" / "legacy.md").read_text() == "legacy template\n"
                      and not (base / "commands").exists())
                write(base / "commands" / "legacy.md", "new source\n")
            proc = run(binary, proj, ["--session", "trigger.jsonl"], base_env(proj))
            for base in [agent, proj / ".pi"]:
                check(f"{label} preserves prompt collision at {base.name}", proc.returncode == 0
                      and (base / "commands" / "legacy.md").read_text() == "new source\n"
                      and (base / "prompts" / "legacy.md").read_text() == "legacy template\n")
        finally:
            shutil.rmtree(root, ignore_errors=True)

    print("FAILURES:", FAILURES if FAILURES else "none")
    return 1 if FAILURES else 0


if __name__ == "__main__":
    raise SystemExit(main())
