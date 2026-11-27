#!/usr/bin/env python3
"""Same session-operation probe against Pi 1.0.0 and the Rust port.

Usage: python3 tests/reference/extension-session-operations.py <pi> <rust>

Covers ExtensionCommandContext replacement operations (newSession, fork,
navigateTree, switchSession, reload), the command-only context methods, the
before-operation cancellation hooks, hostile stale contexts, persisted session
branches, and ctx.compact callback/event ordering.  Random session ids, leaf
ids, generated filenames, and temp roots are normalised before comparison.
"""
import json
import os
import queue
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

PI, RUST = (str(Path(arg).resolve(strict=True)) for arg in sys.argv[1:])

EXT = r'''
import * as fs from "node:fs";
export default function (pi) {
  const log = process.env.PI_FIXTURE_LOG;
  const rec = (o) => { if (log) fs.appendFileSync(log, JSON.stringify(o) + "\n"); };
  const methods = (ctx) => Object.fromEntries(
    ["newSession", "fork", "navigateTree", "switchSession", "reload", "getSystemPromptOptions"]
      .map((name) => [name, typeof ctx[name]]));
  const snap = (tag, ctx) => ({
    tag,
    leaf: ctx.sessionManager.getLeafId(),
    file: ctx.sessionManager.getSessionFile() ? ctx.sessionManager.getSessionFile().split("/").pop() : null,
    id: ctx.sessionManager.getSessionId(),
    entries: ctx.sessionManager.getEntries().length,
    branch: ctx.sessionManager.getBranch().length,
    names: ctx.sessionManager.getEntries().map((e) => [e.type, e.message?.role ?? e.customType ?? null]),
  });
  const stale = (ctx) => {
    try { ctx.getSystemPromptOptions(); rec({op: "oldOk"}); }
    catch (e) { rec({op: "oldErr", message: String(e.message || e)}); }
  };
  let cancelMode = null;
  pi.on("session_before_switch", (e) => {
    rec({op: "beforeSwitch", reason: e.reason, mode: cancelMode,
         target: e.targetSessionFile ? e.targetSessionFile.split("/").pop() : null});
    if (cancelMode === "switch") return {cancel: true};
  });
  pi.on("session_before_fork", (e) => {
    rec({op: "beforeFork", entryId: e.entryId, position: e.position, mode: cancelMode});
    if (cancelMode === "fork") return {cancel: true};
  });
  pi.on("session_before_tree", (e) => {
    const p = e.preparation || {};
    rec({op: "beforeTree", keys: Object.keys(e).sort(),
         targetId: p.targetId, oldLeafId: p.oldLeafId, commonAncestorId: p.commonAncestorId,
         entries: (p.entriesToSummarize || []).map((x) => x.id),
         userWantsSummary: p.userWantsSummary, label: p.label ?? null,
         customInstructions: p.customInstructions ?? null,
         replaceInstructions: p.replaceInstructions ?? null, mode: cancelMode});
    if (cancelMode === "tree") return {cancel: true};
  });
  pi.on("session_start", (e, ctx) => rec({op: "start", reason: e.reason, ...snap("start", ctx)}));
  pi.on("session_shutdown", (e) => rec({op: "shutdown", reason: e.reason}));
  pi.on("session_tree", (e) => rec({
    op: "tree", keys: Object.keys(e).sort(), old: e.oldLeafId, new: e.newLeafId,
    fromExtension: e.fromExtension, summaryType: e.summaryEntry?.type ?? null,
  }));
  pi.on("session_before_compact", (e) => {
    const p = e.preparation || {};
    rec({op: "beforeCompact", keys: Object.keys(e).sort(), prepKeys: Object.keys(p).sort(),
         customInstructions: e.customInstructions ?? null, reason: e.reason,
         willRetry: e.willRetry, first: p.firstKeptEntryId, tokens: p.tokensBefore,
         previousSummary: p.previousSummary ?? null});
    return {compaction: {summary: "FIXTURE SUMMARY", firstKeptEntryId: p.firstKeptEntryId,
                         tokensBefore: p.tokensBefore, details: {source: "fixture"}}};
  });
  pi.on("session_compact", (e) => rec({
    op: "compactEvent", keys: Object.keys(e).sort(),
    entryKeys: Object.keys(e.compactionEntry || {}).sort(), fromExtension: e.fromExtension,
    reason: e.reason, willRetry: e.willRetry, summary: e.compactionEntry?.summary,
  }));
  pi.on("session_compact_failed", (e) => rec({
    op: "compactFailed", keys: Object.keys(e).sort(), errorMessage: e.errorMessage ?? null,
    aborted: e.aborted, fromExtension: e.fromExtension, reason: e.reason,
    willRetry: e.willRetry,
  }));
  const cmd = (name, fn) => pi.registerCommand(name, {description: name, handler: async (args, ctx) => fn(args, ctx)});

  cmd("sess-options", async (a, ctx) => {
    const o = ctx.getSystemPromptOptions();
    rec({op: "options", same: o === ctx.getSystemPromptOptions(),
         keys: Object.keys(o).sort(),
         types: Object.fromEntries(Object.keys(o).sort().map((k) => [k, typeof o[k]])),
         value: o});
  });
  cmd("sess-info", async (a, ctx) => rec({op: "info", ...snap("info", ctx), methods: methods(ctx)}));
  cmd("sess-new", async (a, ctx) => {
    let withResult = "none";
    const result = await ctx.newSession({withSession: async (c) => {
      withResult = snap("withSession", c);
      rec({op: "withMethods", types: methods(c)});
    }});
    rec({op: "newResult", keys: Object.keys(result).sort(), value: result});
    if (withResult !== "none") rec(withResult);
    await stale(ctx);
  });
  cmd("sess-new-no", async (a, ctx) => {
    const result = await ctx.newSession();
    rec({op: "newNoResult", keys: Object.keys(result).sort(), value: result});
  });
  cmd("sess-fork-before", async (a, ctx) => {
    const result = await ctx.fork("u2", {position: "before"});
    rec({op: "forkBefore", keys: Object.keys(result).sort(), value: result});
    await stale(ctx);
  });
  cmd("sess-fork-at", async (a, ctx) => {
    const result = await ctx.fork("u1", {position: "at"});
    rec({op: "forkAt", keys: Object.keys(result).sort(), value: result});
    await stale(ctx);
  });
  cmd("sess-fork-default", async (a, ctx) => {
    const result = await ctx.fork("u2");
    rec({op: "forkDefault", keys: Object.keys(result).sort(), value: result});
  });
  cmd("sess-fork-with", async (a, ctx) => {
    let withResult = "none";
    const result = await ctx.fork("u1", {position: "at", withSession: async (c) => {
      withResult = snap("forkWith", c);
    }});
    rec({op: "forkWithResult", keys: Object.keys(result).sort(), value: result});
    if (withResult !== "none") rec(withResult);
  });
  cmd("sess-fork-invalid", async (a, ctx) => {
    try {
      const result = await ctx.fork("a1", {position: "before"});
      rec({op: "forkInvalid", keys: Object.keys(result).sort(), value: result});
    } catch (e) { rec({op: "forkInvalidErr", message: String(e.message || e)}); }
  });
  const nav = (name, target, options) => cmd(name, async (a, ctx) => {
    try {
      const result = await ctx.navigateTree(target, options);
      rec({op: name, keys: Object.keys(result).sort(), value: result});
      if (result.cancelled !== true) rec(snap(name + "After", ctx));
    } catch (e) { rec({op: name + "Err", message: String(e.message || e)}); }
  });
  nav("sess-nav-entry", "a1");
  nav("sess-nav-user", "u2");
  nav("sess-nav-missing", "nope");
  nav("sess-nav-current", "a2");
  nav("sess-nav-label", "a1", {label: "nav-label"});
  cmd("sess-nav-label-check", async (a, ctx) => {
    rec({op: "navLabel", value: ctx.sessionManager.getLabel("a1") ?? null});
  });
  cmd("sess-switch", async (a, ctx) => {
    const result = await ctx.switchSession("%ALT%");
    rec({op: "switch", keys: Object.keys(result).sort(), value: result});
    await stale(ctx);
  });
  cmd("sess-switch-missing", async (a, ctx) => {
    const result = await ctx.switchSession("%MISSING%");
    rec({op: "switchMissing", keys: Object.keys(result).sort(), value: result});
  });
  cmd("sess-switch-with", async (a, ctx) => {
    let withResult = "none";
    const result = await ctx.switchSession("%ALT%", {withSession: async (c) => {
      withResult = snap("switchWith", c);
    }});
    rec({op: "switchWithResult", keys: Object.keys(result).sort(), value: result});
    if (withResult !== "none") rec(withResult);
  });
  cmd("sess-reload", async (a, ctx) => {
    const result = await ctx.reload();
    rec({op: "reload", type: typeof result, value: result === undefined ? "undefined" : result});
    await stale(ctx);
  });
  cmd("sess-cancel-new", async (a, ctx) => {
    cancelMode = "switch";
    const result = await ctx.newSession();
    cancelMode = null;
    rec({op: "cancelNew", keys: Object.keys(result).sort(), value: result});
    await stale(ctx);
  });
  cmd("sess-cancel-fork", async (a, ctx) => {
    cancelMode = "fork";
    const result = await ctx.fork("u2", {position: "before"});
    cancelMode = null;
    rec({op: "cancelFork", keys: Object.keys(result).sort(), value: result});
    await stale(ctx);
  });
  cmd("sess-cancel-nav", async (a, ctx) => {
    cancelMode = "tree";
    const result = await ctx.navigateTree("a1");
    cancelMode = null;
    rec({op: "cancelNav", keys: Object.keys(result).sort(), value: result});
    await stale(ctx);
  });
  cmd("sess-compact", async (a, ctx) => {
    const result = await new Promise((resolve) => {
      let done = false;
      const finish = (o) => { if (done) return; done = true; rec(o); resolve("callback"); };
      const returned = ctx.compact({
        onComplete: (x) => finish({op: "compactComplete", value: x}),
        onError: (e) => finish({op: "compactError", name: e?.name,
          message: String(e?.message || e), isError: e instanceof Error}),
      });
      rec({op: "compactReturn", type: typeof returned});
      setTimeout(() => finish({op: "compactTimeout"}), 2000);
    });
    rec({op: "compactResult", value: result});
  });
  cmd("sess-compact-ok", async (a, ctx) => {
    const result = await new Promise((resolve) => {
      let done = false;
      const finish = (o) => { if (done) return; done = true; rec(o); resolve("callback"); };
      const returned = ctx.compact({
        customInstructions: "fixture focus",
        onComplete: (x) => finish({op: "compactComplete", keys: Object.keys(x || {}).sort(), value: x}),
        onError: (e) => finish({op: "compactError", name: e?.name,
          message: String(e?.message || e), isError: e instanceof Error}),
      });
      rec({op: "compactReturn", type: typeof returned});
      setTimeout(() => finish({op: "compactTimeout"}), 2000);
    });
    rec({op: "compactResult", value: result});
  });
}
'''.replace("%ALT%", "%ALT%").replace("%MISSING%", "%MISSING%")

CASES = {
    "info": ["sess-info"],
    "options": ["sess-options"],
    "fork-before": ["sess-fork-before", "sess-info"],
    "fork-at": ["sess-fork-at", "sess-info"],
    "fork-default": ["sess-fork-default", "sess-info"],
    "fork-with": ["sess-fork-with", "sess-info"],
    "fork-invalid": ["sess-fork-invalid", "sess-info"],
    "nav-entry": ["sess-nav-entry", "sess-info"],
    "nav-user": ["sess-nav-user", "sess-info"],
    "nav-missing": ["sess-nav-missing", "sess-info"],
    "nav-current": ["sess-nav-current", "sess-info"],
    "nav-label": ["sess-nav-label", "sess-nav-label-check", "sess-info"],
    "new": ["sess-new", "sess-info"],
    "new-no": ["sess-new-no", "sess-info"],
    "switch": ["sess-switch", "sess-info"],
    "switch-missing": ["sess-switch-missing", "sess-info"],
    "switch-with": ["sess-switch-with", "sess-info"],
    "reload": ["sess-reload", "sess-info"],
    "cancel-new": ["sess-cancel-new", "sess-info"],
    "cancel-fork": ["sess-cancel-fork", "sess-info"],
    "cancel-nav": ["sess-cancel-nav", "sess-info"],
    "compact-error": ["sess-compact"],
    "compact-success": ["sess-compact-ok"],
}

UUID = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}")
SHORT_ID = re.compile(r"\b[0-9a-f]{8}\b")
NEW_FILE = re.compile(r"\d{4}-\d\d-\d\dT\d\d-\d\d-\d\d-\d+Z_[^\"\s]+\.jsonl")


def normalise(value, root):
    if isinstance(value, str):
        value = value.replace(root, "<ROOT>")
        value = NEW_FILE.sub("<NEW>.jsonl", value)
        value = UUID.sub("<UUID>", value)
        return SHORT_ID.sub("<ID>", value)
    if isinstance(value, list):
        return [normalise(item, root) for item in value]
    if isinstance(value, dict):
        return {normalise(key, root): normalise(item, root) for key, item in value.items()}
    return value


def run(binary, ops):
    root = Path(tempfile.mkdtemp(prefix="sessops-")).resolve()
    (root / "agent").mkdir()
    (root / "work").mkdir()
    (root / "sessions").mkdir()
    (root / "agent" / "settings.json").write_text("{}")

    def header(session_id):
        return {"type": "session", "version": 3, "id": session_id, "cwd": str(root / "work")}

    def message(entry_id, parent_id, role, text):
        content = text if role == "user" else [{"type": "text", "text": text}]
        extra = {} if role == "user" else {"stopReason": "stop"}
        return {"type": "message", "id": entry_id, "parentId": parent_id,
                "message": {"role": role, "content": content, **extra}}

    seed = [header("seed"), message("u1", None, "user", "first"),
            message("a1", "u1", "assistant", "answer one"),
            message("u2", "a1", "user", "second"),
            message("a2", "u2", "assistant", "answer two")]
    (root / "sessions" / "seed.jsonl").write_text(
        "\n".join(json.dumps(entry) for entry in seed) + "\n")
    alt = [header("alt"), message("v1", None, "user", "alternate")]
    (root / "sessions" / "alt.jsonl").write_text(
        "\n".join(json.dumps(entry) for entry in alt) + "\n")
    (root / "work" / "ext.ts").write_text(
        EXT.replace("%ALT%", (root / "sessions" / "alt.jsonl").as_posix())
           .replace("%MISSING%", (root / "sessions" / "missing.jsonl").as_posix()))
    inherited = ("PATH", "SystemRoot", "WINDIR", "ComSpec", "PATHEXT", "TMP", "TEMP",
                 "TMPDIR", "ProgramFiles", "ProgramW6432", "LANG")
    env = dict({k: os.environ[k] for k in inherited if k in os.environ},
               HOME=str(root), USERPROFILE=str(root), APPDATA=str(root / "roaming"),
               LOCALAPPDATA=str(root / "local"), PI_CODING_AGENT_DIR=str(root / "agent"),
               PI_FIXTURE_LOG=str(root / "fixture.log"))
    process = subprocess.Popen(
        [binary, "--mode", "rpc", "--offline", "--session",
         str(root / "sessions" / "seed.jsonl"), "-e", "./ext.ts"],
        cwd=root / "work", env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE, text=True, bufsize=1)
    lines = queue.Queue()
    threading.Thread(target=lambda: [lines.put(line) for line in process.stdout],
                     daemon=True).start()

    output = []
    for number, command in enumerate(ops, 1):
        process.stdin.write(json.dumps({"type": "prompt", "id": f"q{number}",
                                        "message": "/" + command}) + "\n")
        process.stdin.flush()
        deadline = time.time() + 30
        while True:
            try:
                event = json.loads(lines.get(timeout=max(0.01, deadline - time.time())))
            except queue.Empty:
                raise TimeoutError(f"{command} did not respond") from None
            output.append(event)
            if event.get("id") == f"q{number}":
                break
            if time.time() > deadline:
                raise TimeoutError(f"{command} did not respond") from None
    process.stdin.close()
    code = process.wait(timeout=30)
    stderr = process.stderr.read()
    log = [json.loads(line) for line in (root / "fixture.log").read_text().splitlines()]
    files = {}
    for path in sorted((root / "sessions").glob("*.jsonl")):
        entries = [json.loads(line) for line in path.read_text().splitlines()]
        files[path.name] = [
            [entry.get("type"), entry.get("id"), entry.get("parentId"),
             entry.get("message", {}).get("role") or entry.get("custom_type")
             or entry.get("customType"),
             entry.get("message", {}).get("content")
             if isinstance(entry.get("message", {}).get("content"), str) else ""]
            for entry in entries]
    result = {
        "code": code,
        "stderr": stderr,
        "responses": [event for event in output if event.get("type") == "response"],
        "events": [event.get("type") for event in output],
        "compaction": [event for event in output
                       if event.get("type") in ("compaction_start", "compaction_end")],
        "log": log,
        "files": files,
    }
    shutil.rmtree(root, ignore_errors=True)
    return normalise(result, str(root))


def differences(expected, actual, path="result"):
    if type(expected) is not type(actual):
        return [f"{path}: expected {expected!r}, got {actual!r}"]
    if isinstance(expected, dict):
        problems = []
        for key in sorted(set(expected) | set(actual)):
            if key not in expected:
                problems.append(f"{path}.{key}: unexpected {actual[key]!r}")
            elif key not in actual:
                problems.append(f"{path}.{key}: missing (expected {expected[key]!r})")
            else:
                problems += differences(expected[key], actual[key], f"{path}.{key}")
        return problems
    if isinstance(expected, list):
        if len(expected) != len(actual):
            return [f"{path}: expected {len(expected)} items, got {len(actual)}"]
        problems = []
        for index, (left, right) in enumerate(zip(expected, actual)):
            problems += differences(left, right, f"{path}[{index}]")
        return problems
    if expected != actual:
        return [f"{path}: expected {expected!r}, got {actual!r}"]
    return []


problems = []
for name, ops in CASES.items():
    try:
        pi_result = run(PI, ops)
        rust_result = run(RUST, ops)
        failures = differences(pi_result, rust_result)
    except Exception as error:
        failures = [f"probe failed: {error!r}"]
    if failures:
        problems.append((name, failures))

if problems:
    for name, failures in problems:
        print(f"FAIL {name}")
        for failure in failures:
            print(f"  {failure}")
    print(f"FAILED: {len(problems)} case(s) differ")
    sys.exit(1)
print(f"PASS: {len(CASES)} session-operation cases match Pi and the Rust port")
