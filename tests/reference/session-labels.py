#!/usr/bin/env python3
"""Session label, entry-projection and branch-persistence parity differential.

Usage: python3 tests/reference/session-labels.py <pi> <rust>

Maps the pinned upstream session-manager suites to extension and RPC flows:

labels.test.ts
1. sets and gets labels                  -> extension case set
2. clears labels with undefined          -> extension case clear
3. last label wins                       -> extension case last
4. labels are included in tree nodes     -> extension case tree
5. labels are preserved in createBranchedSession -> RPC case clone
6. rewires children of removed labels when forking -> RPC cases clone/fork
7. labels not on path are not preserved in createBranchedSession -> RPC cases
8. labels are not included in buildSessionContext -> extension case context
9. throws when labeling non-existent entry -> extension case missing

save-entry.test.ts (SessionManager.saveCustomEntry > saves custom entries and
includes them in tree traversal) -> extension case custom and its saved/reopen
entry list.

Randomly generated label/custom IDs and timestamps are normalized. Fixture
entry IDs, label timestamps, entry order and paths are compared exactly.
"""
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

PI, RUST = (str(Path(binary).resolve()) for binary in sys.argv[1:3])
FAIL = []

STABLE_IDS = {"u1", "a1", "s1", "c1", "u2"}


def check(label, condition, detail=""):
    if not condition:
        FAIL.append(label)
        print(f"FAIL {label} {detail}")


def compare(label, pi, rust):
    check(label, pi == rust, f"pi={pi!r} rust={rust!r}")


def project(root, name):
    path = root / name
    path.mkdir()
    (path / "agent").mkdir()
    return path


def env_for(project):
    env = {
        "HOME": str(project / "home"),
        "PI_CODING_AGENT_DIR": str(project / "agent"),
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "PI_OFFLINE": "1",
        "OPENROUTER_API_KEY": "fake",
    }
    Path(env["HOME"]).mkdir(exist_ok=True)
    return env


HEADER = {"type": "session", "version": 3, "id": "labels-probe", "cwd": "PLACEHOLDER"}


def message(entry_id, parent, role, text, timestamp):
    content = text if role == "user" else [{"type": "text", "text": text}]
    value = {"role": role, "content": content}
    if role == "assistant":
        value.update({
            "api": "anthropic-messages", "provider": "anthropic", "model": "test",
            "usage": {"input": 1, "output": 1, "cacheRead": 0, "cacheWrite": 0,
                      "totalTokens": 2, "cost": {"input": 0, "output": 0,
                                                 "cacheRead": 0, "cacheWrite": 0, "total": 0}},
            "stopReason": "stop",
        })
    return {"type": "message", "id": entry_id, "parentId": parent,
            "timestamp": timestamp, "message": value}


PROBE = r'''
import {writeFileSync} from "node:fs";
export default pi => {
  const findNode = (nodes, id) => {
    for (const node of nodes) {
      if (node.entry.id === id) return node;
      const found = findNode(node.children, id);
      if (found) return found;
    }
    return undefined;
  };
  const snapshot = (s, rootId) => {
    const node = findNode(s.getTree(), rootId);
    return {label: node?.label, labelTimestamp: node?.labelTimestamp};
  };
  const records = [];
  const rec = (op, value) => records.push({op, value});
  pi.registerCommand("probe", {handler: async (_args, {sessionManager:s}) => {
    rec("initial", [s.getLabel("u1"), s.getLabel("a1")]);
    pi.setLabel("u1", "checkpoint");
    const setEntry = s.getEntries().at(-1);
    rec("set", [s.getLabel("u1"), setEntry.type, Object.hasOwn(setEntry, "label"),
                setEntry.label, snapshot(s, "u1").label,
                snapshot(s, "u1").labelTimestamp === setEntry.timestamp, setEntry.targetId,
                setEntry.id === s.getLeafId() && s.getEntry(setEntry.id).id === setEntry.id]);
    pi.setLabel("u1", undefined);
    const clearEntry = s.getEntries().at(-1);
    rec("clear", [s.getLabel("u1"), Object.hasOwn(clearEntry, "label"),
                  clearEntry.label === undefined, snapshot(s, "u1").label]);
    for (const label of ["first", "second", "third"]) pi.setLabel("u1", label);
    const lastEntry = s.getEntries().at(-1);
    rec("last", [s.getLabel("u1"), snapshot(s, "u1").label,
                 snapshot(s, "u1").labelTimestamp === lastEntry.timestamp,
                 s.getEntries().filter(e => e.type === "label" && e.targetId === "u1")
                   .map(e => e.label)]);
    pi.setLabel("a1", "response");
    const tree = s.getTree();
    const root = findNode(tree, "u1");
    const response = findNode(tree, "a1");
    rec("tree", [root.label, typeof root.labelTimestamp,
                 response.label, typeof response.labelTimestamp,
                 root.children.some(n => n.entry.id === response.entry.id),
                 root.labelTimestamp === lastEntry.timestamp,
                 response.labelTimestamp === s.getEntry(s.getLeafId()).timestamp]);
    pi.appendEntry("my_data", {foo: "bar"});
    const custom = s.getEntries().at(-1);
    rec("custom", {
      type: custom.type, customType: custom.customType, data: custom.data,
      parentId: custom.parentId, leaf: s.getLeafEntry().id,
      branch: s.getBranch().map(e => e.type === "message" ? e.id : e.type),
      entryAfter: s.getEntry(custom.id).id,
      treeHas: treeContains(s.getTree(), custom.id),
      contextHas: s.buildContextEntries().some(e => e.id === custom.id),
      projectionHas: s.buildSessionProjection().entries.some(e => e.sourceEntry.id === custom.id),
    });
    pi.setLabel(custom.id, "saved");
    const projection = s.buildSessionProjection();
    const context = s.buildSessionContext();
    rec("context", {
      contextMessages: context.messages.map(m => m.role),
      projectionMessages: projection.messages.map(m => m.role),
      contextKeys: Object.keys(context).sort(),
      contextEntryTypes: s.buildContextEntries().map(e => e.type),
      projectionEntryTypes: projection.entries.map(e => e.sourceEntry.type),
      projectionCustomMessages: projection.entries.find(e => e.sourceEntry.id === custom.id)?.messages.length,
      labelInContext: s.buildContextEntries().some(e => e.type === "label"),
      contextHasEntryKey: Object.hasOwn(context, "entries"),
      savedLabel: s.getLabel(custom.id),
    });
    try { pi.setLabel("non-existent", "x"); rec("missing", "no error"); }
    catch (error) { rec("missing", error.message); }
    writeFileSync("observed.json", JSON.stringify(records));
  }});
  pi.registerCommand("reopen", {handler: (_args, {sessionManager:s}) => {
    writeFileSync("reopen.json", JSON.stringify({
      labels: [s.getLabel("u1"), s.getLabel("a1"), s.getLabel("c1")],
      custom: s.getEntries().find(e => e.type === "custom"),
      tree: s.getTree().filter(n => n.label).map(n => [n.entry.id, n.label]),
      contextTypes: s.buildSessionContext().messages.map(m => m.role),
    }));
  }});
};
function treeContains(nodes, id) {
  return nodes.some(node => node.entry.id === id || treeContains(node.children, id));
}
'''


def fixture_entries(project_path):
    entries = [
        dict(HEADER, cwd=str(project_path)),
        message("u1", None, "user", "hello", "2026-01-01T00:00:00Z"),
        message("a1", "u1", "assistant", "hi", "2026-01-01T00:00:01Z"),
    ]
    return entries


def run_probe(binary, root, name, command, fixture):
    directory = project(root, name)
    (directory / "probe.mjs").write_text(PROBE)
    session = directory / "labels.jsonl"
    session.write_text("\n".join(json.dumps(entry) for entry in fixture(directory)) + "\n")
    proc = subprocess.run(
        [binary, "-p", "--offline", "-ne", "-e", "./probe.mjs", "--session", "labels.jsonl", command],
        cwd=directory, env=env_for(directory), stdin=subprocess.DEVNULL,
        capture_output=True, text=True, timeout=60,
    )
    result = {"exit": proc.returncode, "stdout": proc.stdout, "stderr": proc.stderr,
              "directory": directory, "session": session}
    for key in ("observed.json", "reopen.json"):
        path = directory / key
        result[key] = json.loads(path.read_text()) if path.exists() else None
    return result


def extension_results(binary):
    root = Path(tempfile.mkdtemp(prefix="pi-labels-extension-"))
    try:
        probe = run_probe(binary, root, "probe", "/probe", fixture_entries)
        reopen = None
        if probe["observed.json"] is not None:
            directory = probe["directory"]
            proc = subprocess.run(
                [binary, "-p", "--offline", "-ne", "-e", "./probe.mjs",
                 "--session", "labels.jsonl", "/reopen"],
                cwd=directory, env=env_for(directory), stdin=subprocess.DEVNULL,
                capture_output=True, text=True, timeout=60,
            )
            reopened = directory / "reopen.json"
            reopen = {"exit": proc.returncode, "stdout": proc.stdout, "stderr": proc.stderr,
                      "reopen.json": json.loads(reopened.read_text()) if reopened.exists() else None}
        saved = []
        if probe["session"].exists():
            saved = [json.loads(line) for line in probe["session"].read_text().splitlines() if line.strip()]
        return {"probe": {k: v for k, v in probe.items()
                          if k not in ("directory", "session")},
                "reopen": reopen,
                "saved": saved}
    finally:
        shutil.rmtree(root, ignore_errors=True)


CLONE_FIXTURE = [
    HEADER,
    message("u1", None, "user", "hello", "2026-01-01T00:00:00Z"),
    message("a1", "u1", "assistant", "hi", "2026-01-01T00:00:01Z"),
    message("s1", "u1", "user", "off path", "2026-01-01T00:00:02Z"),
    {"type": "label", "id": "lsib", "parentId": "a1", "timestamp": "t-off-path",
     "targetId": "s1", "label": "off-path"},
    {"type": "label", "id": "lroot1", "parentId": "lsib", "timestamp": "t-first",
     "targetId": "u1", "label": "first"},
    {"type": "label", "id": "lroot2", "parentId": "lroot1", "timestamp": "t-second",
     "targetId": "u1", "label": "second"},
    {"type": "label", "id": "la1", "parentId": "lroot2", "timestamp": "t-reply",
     "targetId": "a1", "label": "reply"},
    {"type": "custom", "id": "c1", "parentId": "la1", "customType": "saved",
     "data": {"foo": "bar"}},
    message("u2", "c1", "user", "followup", "2026-01-01T00:00:03Z"),
    {"type": "label", "id": "lfollow", "parentId": "u2", "timestamp": "t-latest",
     "targetId": "u2", "label": "latest"},
]


def validate_fixture(directory):
    return [dict(entry, cwd=str(directory)) if entry["type"] == "session" else entry
            for entry in CLONE_FIXTURE]


class Rpc:
    def __init__(self, binary, directory):
        self.proc = subprocess.Popen(
            [binary, "--offline", "--mode", "rpc", "-ne", "--session", "source.jsonl"],
            cwd=directory, env=env_for(directory), stdin=subprocess.PIPE,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
        )

    def command(self, value):
        self.proc.stdin.write(json.dumps(value) + "\n")
        self.proc.stdin.flush()
        while True:
            line = self.proc.stdout.readline()
            if not line:
                raise RuntimeError(self.proc.stderr.read())
            frame = json.loads(line)
            if frame.get("type") == "response" and frame.get("id") == value["id"]:
                return frame

    def close(self):
        try:
            self.proc.stdin.write('{"type":"quit"}\n')
            self.proc.stdin.flush()
            self.proc.wait(timeout=5)
        except Exception:
            self.proc.kill()


def canon_tree(nodes):
    aliases = {}

    def alias(entry_id, entry_type):
        if entry_id is None:
            return None
        if entry_id in STABLE_IDS:
            return entry_id
        if entry_type == "thinking_level_change":
            return "thinking"
        aliases.setdefault(entry_id, f"new{len(aliases) + 1}")
        return aliases[entry_id]

    def walk(node):
        entry = node["entry"]
        result = {
            "id": alias(entry.get("id"), entry.get("type")),
            "parentId": alias(entry.get("parentId"), "parent"),
            "type": entry.get("type"),
            "targetId": entry.get("targetId"),
            "label": node.get("label"),
            "labelTimestamp": node.get("labelTimestamp"),
        }
        if entry.get("type") == "custom":
            result.update(customType=entry.get("customType"), data=entry.get("data"))
        result["children"] = [walk(child) for child in node.get("children", [])]
        return result

    return [walk(node) for node in nodes]


def canon_entries(entries):
    aliases = {}
    types = {entry.get("id"): entry.get("type") for entry in entries}

    def alias(entry_id):
        if entry_id is None:
            return None
        if entry_id in STABLE_IDS:
            return entry_id
        entry_type = types.get(entry_id)
        if entry_type in ("thinking_level_change", "session"):
            return entry_type
        aliases.setdefault(entry_id, f"new{len(aliases) + 1}")
        return aliases[entry_id]

    result = []
    for entry in entries:
        timestamp = entry.get("timestamp")
        fixed_timestamp = (timestamp is None or timestamp.startswith("2026-01-01")
                           or timestamp.startswith("t-"))
        item = {
            "id": alias(entry.get("id")),
            "parentId": alias(entry.get("parentId")),
            "type": entry.get("type"),
            "targetId": alias(entry.get("targetId")),
            "label": entry.get("label"),
            "timestamp": timestamp if fixed_timestamp else None,
        }
        if entry.get("type") == "custom":
            item.update(customType=entry.get("customType"), data=entry.get("data"))
        result.append(item)
    return result


def branch_results(binary):
    root = Path(tempfile.mkdtemp(prefix="pi-labels-branch-"))
    try:
        results = {}
        for action in ("clone", "fork"):
            directory = project(root, action)
            (directory / "source.jsonl").write_text(
                "\n".join(json.dumps(entry) for entry in validate_fixture(directory)) + "\n")
            rpc = Rpc(binary, directory)
            try:
                initial = rpc.command({"type": "get_tree", "id": "initial"})
                if action == "clone":
                    response = rpc.command({"type": "clone", "id": "branch"})
                else:
                    response = rpc.command({"type": "fork", "entryId": "u2", "id": "branch"})
                tree = rpc.command({"type": "get_tree", "id": "tree"})
                entries = rpc.command({"type": "get_entries", "id": "entries"})
                messages = rpc.command({"type": "get_messages", "id": "messages"})
                state = rpc.command({"type": "get_state", "id": "state"})
            finally:
                rpc.close()
            saved_path = Path(state["data"]["sessionFile"])
            if not saved_path.is_absolute():
                saved_path = directory / saved_path
            saved = [json.loads(line) for line in saved_path.read_text().splitlines() if line.strip()]
            # Reopen the cloned/forked file in a fresh process.
            proc = subprocess.Popen(
                [binary, "--offline", "--mode", "rpc", "-ne", "--session", str(saved_path)],
                cwd=directory, env=env_for(directory), stdin=subprocess.PIPE,
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
            )
            reuse = Rpc.__new__(Rpc)
            reuse.proc = proc
            try:
                reopen = reuse.command({"type": "get_tree", "id": "reopen"})
            finally:
                reuse.close()
            results[action] = {
                "response": {key: response.get(key) for key in ("success", "cancelled", "data")},
                "initial": canon_tree(initial["data"]["tree"]),
                "tree": canon_tree(tree["data"]["tree"]),
                "reopen": canon_tree(reopen["data"]["tree"]),
                "entries": canon_entries(entries["data"]["entries"]),
                "saved": canon_entries(saved),
                "messages": [entry.get("role") for entry in messages["data"]["messages"]],
            }
        return results
    finally:
        shutil.rmtree(root, ignore_errors=True)


def by_op(records):
    return {record["op"]: record["value"] for record in records or []}


def normalize_stderr(value):
    if value is None:
        return None
    return "".join(line for line in value.splitlines(True)
                   if not line.startswith("Warning: Could not restore model "))


def normalize_ids(value, aliases=None):
    """Replace generated 8-hex entry IDs by first-seen aliases."""
    if aliases is None:
        aliases = {}
    if isinstance(value, dict):
        result = {}
        for key, item in value.items():
            if key == "timestamp" and isinstance(item, str) and not (
                    item.startswith("2026-01-01") or item.startswith("t-")):
                result[key] = None
            else:
                result[key] = normalize_ids(item, aliases)
        return result
    if isinstance(value, list):
        return [normalize_ids(item, aliases) for item in value]
    if isinstance(value, str) and re.fullmatch(r"[0-9a-f]{8}", value):
        if value in STABLE_IDS:
            return value
        return aliases.setdefault(value, f"dynamic{len(aliases) + 1}")
    return value


def main():
    extension = {"pi": extension_results(PI), "rust": extension_results(RUST)}
    branches = {"pi": branch_results(PI), "rust": branch_results(RUST)}

    for key in ("probe", "reopen", "saved"):
        pi = extension["pi"][key]
        rust = extension["rust"][key]
        if key == "saved":
            compare("extension.saved.entries", canon_entries(pi), canon_entries(rust))
        elif pi is not None and rust is not None:
            for field in ("exit", "stdout", "stderr", "observed.json", "reopen.json"):
                if field in pi or field in rust:
                    left, right = pi.get(field), rust.get(field)
                    if field == "stderr":
                        left, right = normalize_stderr(left), normalize_stderr(right)
                    else:
                        left, right = normalize_ids(left), normalize_ids(right)
                    compare(f"extension.{key}.{field}", left, right)

    pi_ops = normalize_ids(by_op(extension["pi"]["probe"]["observed.json"]))
    rust_ops = normalize_ids(by_op(extension["rust"]["probe"]["observed.json"]))
    compare("extension.ops", sorted(pi_ops), sorted(rust_ops))
    for op in sorted(set(pi_ops) & set(rust_ops)):
        compare(f"extension.{op}", pi_ops[op], rust_ops[op])

    # Pin the upstream cases independently of cross-binary agreement.
    check("labels.initial", pi_ops.get("initial") == [None, None])
    check("labels.set.target-and-id", pi_ops.get("set", [])[6:] == ["u1", True])
    check("labels.set.get", pi_ops.get("set", [None])[0] == "checkpoint")
    check("labels.set.own-label-property", pi_ops.get("set", [None, None, False])[2] is True)
    check("labels.set.tree-timestamp", pi_ops.get("set", [None] * 6)[5] is True)
    check("labels.clear.undefined", pi_ops.get("clear", [None])[0] is None)
    check("labels.clear.own-label-property", pi_ops.get("clear", [None, False])[1] is True)
    check("labels.last.wins", pi_ops.get("last", [None, None, False, []])[1] == "third")
    check("labels.last.timestamp", pi_ops.get("last", [None] * 3 + [[]])[2] is True)
    check("labels.last.records", pi_ops.get("last", [None] * 4)[3] ==
          ["checkpoint", None, "first", "second", "third"])
    check("labels.tree.root", pi_ops.get("tree", [None])[0] == "third")
    check("labels.tree.child-and-timestamps", pi_ops.get("tree", [])[4:] == [True, True, True])
    check("labels.tree.response", pi_ops.get("tree", [None] * 3)[2] == "response")
    custom = pi_ops.get("custom", {})
    for field in ("type", "customType", "data", "parentId", "leaf", "branch",
                  "entryAfter", "treeHas", "contextHas", "projectionHas"):
        check(f"save-entry.custom.{field}", field in custom)
    check("save-entry.custom.type", custom.get("type") == "custom")
    check("save-entry.custom.customType", custom.get("customType") == "my_data")
    check("save-entry.custom.data", custom.get("data") == {"foo": "bar"})
    check("save-entry.custom.branch",
          custom.get("branch", [])[:2] == ["u1", "a1"]
          and custom.get("branch", [None])[-1] == "custom"
          and "custom" in custom.get("branch", []))
    check("save-entry.custom.tree", custom.get("treeHas") is True)
    check("save-entry.custom.context", custom.get("contextHas") is True)
    check("save-entry.custom.projection", custom.get("projectionHas") is True)
    context = pi_ops.get("context", {})
    check("labels.context.messages", context.get("contextMessages") == ["user", "assistant"])
    check("labels.context.keys", context.get("contextKeys") ==
          ["messages", "model", "thinkingLevel"])
    check("labels.context.label-entry-in-context", context.get("labelInContext") is True)
    check("labels.context.projection-messages", context.get("projectionMessages") ==
          ["user", "assistant"])
    check("labels.context.custom-message-count", context.get("projectionCustomMessages") == 0)
    check("labels.missing", pi_ops.get("missing") == "Entry non-existent not found")
    reopened = extension["pi"]["reopen"]
    reopen = reopened["reopen.json"] if reopened else None
    check("labels.reopen.values", reopen is not None and reopen["labels"][:2] == ["third", "response"])
    check("labels.reopen.custom", reopen is not None and reopen["custom"]["customType"] == "my_data")
    check("labels.reopen.context", reopen is not None and reopen["contextTypes"] == ["user", "assistant"])

    for action in ("clone", "fork"):
        pi = branches["pi"][action]
        rust = branches["rust"][action]
        compare(f"branch.{action}", pi, rust)
        expected_path = ["u1", "a1", "c1"] + ([] if action == "fork" else ["u2"])
        entries = [entry for entry in pi["saved"] if entry["type"] in
                   ("message", "custom") and entry["id"] in STABLE_IDS]
        check(f"branch.{action}.kept-path", [entry["id"] for entry in entries] == expected_path)
        labels = [(entry["targetId"], entry["label"], entry["timestamp"])
                  for entry in pi["saved"] if entry["type"] == "label"]
        expected_labels = [("u1", "second", "t-second"), ("a1", "reply", "t-reply")]
        if action == "clone":
            expected_labels.append(("u2", "latest", "t-latest"))
        check(f"branch.{action}.labels", labels == expected_labels)
        check(f"branch.{action}.off-path-pruned",
              all(entry["targetId"] != "s1" and entry["label"] != "off-path"
                  for entry in pi["saved"]))
        custom = next(entry for entry in pi["saved"] if entry["type"] == "custom")
        check(f"branch.{action}.rewired-custom", custom["parentId"] == "a1")

    print("RESULT:", "FAIL " + ",".join(FAIL) if FAIL else "PASS")
    return 1 if FAIL else 0


if __name__ == "__main__":
    raise SystemExit(main())
