#!/usr/bin/env python3
"""Load each extension in RPC mode (no model call) and report load errors,
registered commands and clean exit.  Usage: ext_matrix.py EXAMPLES_DIR OUT.json"""
import json, os, subprocess, sys, tempfile, shutil
src, out = sys.argv[1:]
B = os.environ["PI_BIN"]
rows = []
for name in sorted(os.listdir(src)):
    p = os.path.join(src, name)
    if name == "README.md": continue
    if os.path.isdir(p) and not any(os.path.exists(os.path.join(p, f)) for f in ("index.ts", "index.js", "package.json")):
        rows.append({"name": name, "status": "skip (no entry point)"}); continue
    work = tempfile.mkdtemp(prefix="extm-")
    env = dict(os.environ, PI_CODING_AGENT_DIR=os.path.join(work, "agent"), MORPH_API_KEY="unused")
    os.makedirs(env["PI_CODING_AGENT_DIR"])
    shutil.copy(os.path.join(os.environ["PI_AGENT"], "models.json"), env["PI_CODING_AGENT_DIR"])
    reqs = '{"id":"c","type":"get_commands"}\n{"id":"s","type":"get_state"}\n'
    try:
        r = subprocess.run([B, "--mode", "rpc", "--offline", "--no-session", "--no-skills", "--provider", "morph",
                            "--model", "morph-dsv41flash", "-e", p], input=reqs, capture_output=True, text=True,
                           timeout=30, cwd=work, env=env)
        events = [json.loads(l) for l in r.stdout.splitlines() if l.startswith("{")]
        cmds = [c["name"] for e in events if e.get("id") == "c" and e.get("success")
                for c in e["data"]["commands"] if c.get("source") == "extension"]
        errs = [json.dumps(e)[:300] for e in events if e.get("type") == "extension_error" or e.get("success") is False]
        ok = any(e.get("id") == "s" and e.get("success") for e in events)
        status = "ok" if ok and r.returncode == 0 and not errs else "FAIL"
        rows.append({"name": name, "status": status, "exit": r.returncode, "commands": cmds,
                     "errors": errs, "stderr": r.stderr[:400]})
    except subprocess.TimeoutExpired:
        rows.append({"name": name, "status": "TIMEOUT"})
    shutil.rmtree(work, ignore_errors=True)
json.dump(rows, open(out, "w"), indent=1)
for x in rows:
    print(x["status"], x["name"], x.get("commands") or "", (x.get("stderr", "") + " ".join(x.get("errors", [])))[:300] if x["status"] != "ok" else "")
from collections import Counter
print(Counter(x["status"] for x in rows))
