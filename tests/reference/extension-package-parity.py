#!/usr/bin/env python3
"""Same fixture package against Pi 1.0.0 and the Rust port.

Usage: python3 tests/reference/extension-package-parity.py <pi> <rust>

Covers: install/list/update/remove (user+project scope), trust gating,
discovery (extensions/prompts/skills via RPC get_commands), extension
lifecycle hooks + command handler + session effect (RPC prompt), and
error surfaces. Outputs are normalized for temp-root paths and the
product name (pi vs pi-port). No network/provider: RPC commands only.
"""
import json, os, shutil, subprocess, sys, tempfile
from pathlib import Path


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

PI, RUST = [str(Path(binary).resolve()) for binary in sys.argv[1:3]]
FAIL = []

EXT = """
import * as fs from "node:fs";
export default function (pi) {
  const log = process.env.PI_FIXTURE_LOG;
  const rec = (o) => { if (log) fs.appendFileSync(log, JSON.stringify(o) + "\\n"); };
  pi.on("session_start", async (e, ctx) => { rec({hook:"session_start", reason:e.reason}); });
  pi.on("before_agent_start", async (e) => { rec({hook:"before_agent_start"}); return {}; });
  pi.on("input", async (e) => { rec({hook:"input", text:e.text}); return {action:"transform", text:e.text}; });
  pi.registerCommand("fixture-hello", { description: "Fixture command",
    handler: async (args, ctx) => { rec({hook:"command", args}); pi.sendMessage({customType:"fixture-msg", content:"hello-from-fixture", display:true}); }});
  pi.registerTool({ name:"fixture_echo", label:"Fixture Echo", description:"Echo fixture",
    parameters:{type:"object", properties:{text:{type:"string"}}, required:["text"]},
    execute: async (id, params) => { rec({hook:"tool", text:params.text}); return {content:[{type:"text", text:"echo:"+params.text}], details:{}}; }});
}
"""

def stage(root: Path):
    pkg = root / "pkg"
    (pkg / "skills" / "fixture-skill").mkdir(parents=True)
    (pkg / "prompts").mkdir(parents=True)
    (pkg / "themes").mkdir(parents=True)
    (pkg / "package.json").write_text(json.dumps({
        "name": "fixture-pkg", "version": "1.0.0", "keywords": ["pi-package"],
        "pi": {"extensions": ["./index.ts"], "skills": ["./skills"], "prompts": ["./prompts/*.md"], "themes": ["./themes/*.json"]}}))
    (pkg / "index.ts").write_text(EXT)
    (pkg / "skills" / "fixture-skill" / "SKILL.md").write_text("---\nname: fixture-skill\ndescription: Fixture skill\n---\nDo fixture things.\n")
    (pkg / "prompts" / "fixture-prompt.md").write_text("Fixture prompt $1\n")
    (pkg / "themes" / "fixture-theme.json").write_text(json.dumps({"name": "fixture-theme", "colors": {}}))
    return pkg

def norm(text, root):
    return (text.replace(str(root), "<ROOT>").replace("pi-port", "pi")
            .replace("/pi ", "/pi ").strip())

def run(binary, root, args, inp=None, cwd=None, extra_env=None):
    agent, work = root / "agent", cwd or (root / "work")
    env = dict(_inherited(), HOME=str(root), PI_CODING_AGENT_DIR=str(agent),
               PI_FIXTURE_LOG=str(root / "fixture.log"), PI_OFFLINE="1")
    if extra_env: env.update(extra_env)
    p = subprocess.run([binary, *args], cwd=work, env=env, input=inp,
                       text=True, capture_output=True, timeout=60)
    return p.returncode, norm(p.stdout, root), norm(p.stderr, root)

def rpc(binary, root, args, lines):
    code, out, err = run(binary, root, ["--mode", "rpc", "--offline", "--no-session", *args],
                         inp="".join(json.dumps(x) + "\n" for x in lines))
    recs = []
    for line in out.splitlines():
        try: recs.append(json.loads(line))
        except Exception: pass
    return code, recs, err

def scenario(binary, label):
    root = Path(tempfile.mkdtemp(prefix="extpkg-")).resolve()
    try:
        (root / "agent").mkdir(); (root / "work").mkdir()
        pkg = stage(root)
        rel = os.path.relpath(pkg, root / "work")
        out = {}
        out["list_empty"] = run(binary, root, ["list"])
        out["install"] = run(binary, root, ["install", rel])
        settings = (root / "agent" / "settings.json")
        out["settings"] = norm(settings.read_text(), root) if settings.exists() else "<missing>"
        out["list"] = run(binary, root, ["list"])
        # Discovery + lifecycle via RPC: get_commands, then extension command.
        (root / "fixture.log").write_text("")
        code, recs, err = rpc(binary, root, [], [{"type": "get_commands", "id": "c1"},
                                                 {"type": "prompt", "id": "p1", "message": "/fixture-hello world"},
                                                 {"type": "get_commands", "id": "c2"}])
        cmds = [r for r in recs if r.get("command") == "get_commands"]
        names = sorted(c["name"] for r in cmds[:1] for c in r.get("data", {}).get("commands", [])
                       if c.get("sourceInfo", {}).get("source") != "builtin") if cmds else []
        out["discovered"] = names
        out["rpc_code"] = code
        log = (root / "fixture.log").read_text() if (root / "fixture.log").exists() else ""
        out["hooks"] = sorted({json.loads(l).get("hook") for l in log.splitlines() if l.strip()})
        # Resume an existing session while the package is still installed.
        # New empty sessions can defer materializing the file until a model turn.
        session = root / "fixture-session.jsonl"
        session.write_text(json.dumps({"type": "session", "version": 3,
            "id": "fixture-session", "timestamp": "2026-01-01T00:00:00.000Z",
            "cwd": str(root / "work")}) + "\n" + json.dumps({
            "type": "message", "id": "seed", "parentId": None,
            "message": {"role": "assistant", "content": [{"type": "text", "text": "seed"}],
                        "stopReason": "stop", "timestamp": 1}}) + "\n")
        code, _, err = run(binary, root, ["--mode", "rpc", "--offline", "--session", str(session)],
                           inp='{"type":"prompt","id":"persist","message":"/fixture-hello persist"}\n')
        assert code == 0, err
        entries = [json.loads(line) for line in session.read_text().splitlines()]
        out["persisted_custom_messages"] = [e["content"] for e in entries
            if e.get("type") == "custom_message" and e.get("customType") == "fixture-msg"]
        assert out["persisted_custom_messages"] == ["hello-from-fixture"], entries
        out["update"] = run(binary, root, ["update", "--extension", rel])
        out["remove"] = run(binary, root, ["remove", rel])
        out["list_after_remove"] = run(binary, root, ["list"])
        # Trust: project-scope install without approve must not load; with approve must load.
        out["install_local"] = run(binary, root, ["install", "-l", "--approve", rel])
        (root / "fixture.log").write_text("")
        _, recs_no, _ = rpc(binary, root, ["--no-approve"], [{"type": "get_commands", "id": "c1"}])
        _, recs_yes, _ = rpc(binary, root, ["--approve"], [{"type": "get_commands", "id": "c1"}])
        def names_of(recs):
            for r in recs:
                if r.get("command") == "get_commands":
                    return sorted(c["name"] for c in r.get("data", {}).get("commands", [])
                                  if c.get("sourceInfo", {}).get("source") != "builtin")
            return []
        out["discovered_noapprove"] = names_of(recs_no)
        out["discovered_approve"] = names_of(recs_yes)
        out["remove_local"] = run(binary, root, ["remove", "-l", "--approve", rel])
        # Errors
        out["err_missing_install"] = run(binary, root, ["install", "./does-not-exist-xyz"])
        out["err_missing_remove"] = run(binary, root, ["remove", "npm:never-installed-xyz"])
        bad = root / "work" / "badpkg"; bad.mkdir()
        (bad / "package.json").write_text("{not json")
        out["err_bad_manifest"] = run(binary, root, ["install", "./badpkg"])
        shutil.rmtree(bad)  # Pi crashes scanning a malformed sibling manifest; isolate cases.
        # Malformed extension load: exit code + stderr diagnostic.
        badext = root / "work" / "bad.ts"
        badext.write_text('throw new Error("boom-load")\n')
        out["err_bad_extension"] = run(binary, root,
            ["--mode", "rpc", "--offline", "--no-session", "-e", str(badext)],
            inp='{"type":"get_commands","id":"1"}\n')
        return out
    finally:
        shutil.rmtree(root, ignore_errors=True)

def main():
    results = {}
    for label, binary in [("pi", PI), ("rust", RUST)]:
        results[label] = scenario(binary, label)
        print(f"--- {label} ---")
        print(json.dumps(results[label], indent=1, default=str)[:4000])
    for key in results["pi"]:
        if results["pi"][key] != results["rust"][key]:
            FAIL.append(key)
            print(f"MISMATCH {key}:\n  pi  ={results['pi'][key]!r}\n  rust={results['rust'][key]!r}")
    print("RESULT:", "FAIL " + ",".join(FAIL) if FAIL else "PASS")
    sys.exit(1 if FAIL else 0)

if __name__ == "__main__":
    main()
