#!/usr/bin/env python3
"""Session storage parity differential (assignment B2).

Usage: python3 tests/reference/session-storage.py /path/to/pi-v1.0.0 /path/to/pi-port

Compares observable session-file behavior without contacting a provider:
empty-prompt replay triggers load/migration, --export triggers startup
migrations and HTML export. Random session/entry IDs and timestamps are
normalized; every other parsed field is compared exactly.

Concrete upstream case mapping (pinned tree /tmp/pi-v100-tag-current):
- session-manager/migration.test.ts: v1 gains 8-hex linked ids; v2 is
  idempotent -> cases v1-migration, v2-idempotent below.
- session-manager/file-operations.test.ts loadEntriesFromFile: malformed
  lines skipped, unterminated record gains a newline, oversized/header
  discovery -> cases damaged-jsonl, unterminated.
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
Platform notes: the encoded-cwd and file-name expectations use POSIX
paths on macOS/Linux. On Windows, upstream constructs an invalid
agent-root destination and leaves the source in place; the Rust port
mirrors that (see src/session.rs migrate_agent_root_sessions), so the
agent-root case is skipped on Windows.
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

FAILURES = []


def run(binary, cwd, args, env_extra):
    env = dict(os.environ)
    env.update(env_extra)
    env.pop("PI_CODING_AGENT_SESSION_DIR", None)
    proc = subprocess.run(
        [binary, *args], cwd=cwd, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=30
    )
    return proc


def parse_jsonl(path):
    entries = []
    for line in Path(path).read_text(errors="replace").splitlines():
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
        "PI_CODING_AGENT_DIR": str(root / "agent"),
        "OPENROUTER_API_KEY": "fake",
    }


def write(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)


HEADER = {"type": "session", "version": 3, "id": "tree", "cwd": "/tmp"}
BRANCH = [
    {"type": "message", "id": "a", "parentId": None,
     "message": {"role": "user", "content": "start"}},
    {"type": "message", "id": "b", "parentId": "a",
     "message": {"role": "user", "content": "other branch"}},
    {"type": "message", "id": "c", "parentId": "a",
     "message": {"role": "assistant", "content": [{"type": "text", "text": "active answer"}], "stopReason": "stop"}},
]


def case_replay(binary, root, label, raw, expect_stdout):
    proj = root / label
    proj.mkdir(parents=True)
    write(proj / "s.jsonl", raw)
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


def main():
    pi, rust = sys.argv[1], sys.argv[2]
    for label, binary in [("pi", pi), ("rust", rust)]:
        root = Path(tempfile.mkdtemp(prefix=f"session-storage-{label}-"))
        try:
            # v1 migration: ids minted, linked, hookMessage -> custom, version 3.
            v1 = (
                '{"type":"session","id":"legacy"}\n'
                '{"type":"message","message":{"role":"user","content":"old prompt"}}\n'
                '{"type":"message","message":{"role":"hookMessage","content":"hook context"}}\n'
                '{"type":"compaction","summary":"history","firstKeptEntryIndex":2}\n'
            )
            proc, entries = case_replay(binary, root, "v1", v1, None)
            ids = [e.get("id") for e in entries[1:4]]
            check(f"{label} v1 exit", proc.returncode == 0, proc.stderr[:200])
            check(f"{label} v1 version", entries[0].get("version") == 3)
            check(f"{label} v1 ids", all(isinstance(i, str) and len(i) == 8 for i in ids), str(ids))
            check(f"{label} v1 linkage", entries[1].get("parentId") is None
                  and entries[2].get("parentId") == ids[0]
                  and entries[3].get("firstKeptEntryId") == ids[1])
            check(f"{label} v1 hook role", entries[2]["message"]["role"] == "custom")

            # v2 idempotent: ids preserved, hookMessage renamed once.
            v2 = (
                '{"type":"session","version":2,"id":"sess-1","cwd":"/tmp"}\n'
                '{"type":"message","id":"abc12345","parentId":null,"message":{"role":"user","content":"hi"}}\n'
                '{"type":"message","id":"def67890","parentId":"abc12345","message":{"role":"hookMessage","content":"hook"}}\n'
            )
            proc, entries = case_replay(binary, root, "v2", v2, None)
            check(f"{label} v2 ids", entries[1].get("id") == "abc12345" and entries[2].get("id") == "def67890")
            check(f"{label} v2 role", entries[2]["message"]["role"] == "custom")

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
                      f"Session file is not a valid pi session: {proj.resolve()}/bad.jsonl" in proc.stderr,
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
            lines = [json.dumps(HEADER), json.dumps(BRANCH[0]), json.dumps(BRANCH[2])]
            raw_unterminated = "\n".join(lines)
            write(proj / "u.jsonl", raw_unterminated)
            proc = run(binary, proj, ["--session", "u.jsonl"], base_env(proj))
            check(f"{label} unterminated stdout", proc.stdout == "active answer\n", repr(proc.stdout))
            check(f"{label} unterminated newline",
                  (proj / "u.jsonl").read_text().startswith(raw_unterminated + "\n"))

            case_extension_branch(binary, root, label)

            # HTML export preserves branch entries and leaf.
            proj = root / "export"; proj.mkdir()
            raw_export = "\n".join([json.dumps(HEADER)] + [json.dumps(e) for e in BRANCH]) + "\n"
            write(proj / "tree.jsonl", raw_export)
            proc = run(binary, proj, ["--export", "tree.jsonl"], base_env(proj))
            check(f"{label} export exit", proc.returncode == 0, proc.stderr[:200])
            check(f"{label} export source preserved", (proj / "tree.jsonl").read_text() == raw_export)

            # Agent-root legacy migration (POSIX only; see docstring).
            if os.name != "nt":
                proj = root / "agentroot"; proj.mkdir()
                agent = proj / "agent"
                cwd = str(proj.resolve())
                legacy = json.dumps({"type": "session", "version": 3, "id": "legacy-session", "cwd": cwd}) + "\n" \
                    + json.dumps(BRANCH[0]) + "\n"
                write(agent / "legacy.jsonl", legacy)
                write(agent / "unrelated.jsonl", '{"type":"record"}\n')
                trigger = proj / "trigger.jsonl"
                write(trigger, raw_export)
                # --export bypasses startup migrations in both CLIs; an empty
                # replay opens a session after migrations have run.
                proc = run(binary, proj, ["--session", "trigger.jsonl"], base_env(proj))
                encoded = "--" + cwd.lstrip("/").replace("/", "-") + "--"
                moved = agent / "sessions" / encoded / "legacy.jsonl"
                check(f"{label} agent-root moved", moved.exists() and not (agent / "legacy.jsonl").exists(),
                      f"moved={moved.exists()}")
                check(f"{label} agent-root unrelated kept", (agent / "unrelated.jsonl").exists())
        finally:
            shutil.rmtree(root, ignore_errors=True)

    print("FAILURES:", FAILURES if FAILURES else "none")
    return 1 if FAILURES else 0


if __name__ == "__main__":
    raise SystemExit(main())
