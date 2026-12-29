#!/usr/bin/env python3
"""Differential package-manager CLI checks: official Pi vs the Rust port.

Every scenario runs the shipped `install/remove/update/list` commands or RPC
resource discovery against isolated temporary registries, Git daemons and
npmCommand wrappers. It never talks to a live package registry.

Usage: python3 tests/reference/package-manager-cli.py [--pi PATH] [--rust PATH]
                                                     [--json REPORT]
"""
import argparse, base64, hashlib, http.server, io, json, os, re, shutil, socket, ssl, subprocess, sys, tarfile, tempfile, threading, time, traceback
from pathlib import Path
from urllib.parse import unquote, urlparse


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

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
DEFAULT_PI = os.environ.get("PI_REFERENCE_BIN", "/tmp/pi-v100-darwin-reference/pi/pi")
DEFAULT_RUST = os.environ.get(
    "PI_RUST_BIN", str(ROOT.parent / "target" / ROOT.name / "debug" / "pi-port")
)

def free_port():
    s = socket.socket(); s.bind(("127.0.0.1", 0)); p = s.getsockname()[1]; s.close(); return p

def build_tgz(name, version, files):
    data = io.BytesIO()
    with tarfile.open(fileobj=data, mode="w:gz") as tf:
        for path, body in files.items():
            b = body.encode() if isinstance(body, str) else body
            ti = tarfile.TarInfo("package/" + path); ti.size = len(b); ti.mode = 0o644; ti.mtime = 1700000000
            tf.addfile(ti, io.BytesIO(b))
    return data.getvalue()

class Registry:
    """Small npm registry with correct base64 SRI metadata."""
    def __init__(self, packages):
        self.port = free_port(); self.packages = packages; self.tarballs = {}
        reg = self
        class H(http.server.BaseHTTPRequestHandler):
            def log_message(self, *a): pass
            def do_GET(self):
                path = unquote(urlparse(self.path).path).lstrip("/")
                if path.startswith("tarballs/"):
                    body = reg.tarballs.get(path.split("/", 1)[1]); typ = "application/octet-stream"
                    if body is None:
                        self.send_response(404); self.end_headers(); return
                else:
                    name = path; vers = reg.packages.get(name)
                    if not vers:
                        self.send_response(404); self.end_headers(); self.wfile.write(b'{"error":"not found"}'); return
                    versions = {}; tags = {"latest": sorted(vers, key=lambda v: [int(x) for x in v.split(".")])[-1]}
                    for v, files in vers.items():
                        tgz = build_tgz(name, v, files); fn = f'{name.replace("/", "-")}-{v}.tgz'.replace("@", "")
                        reg.tarballs[fn] = tgz
                        versions[v] = {"name": name, "version": v, "dist": {
                            "tarball": f"http://127.0.0.1:{reg.port}/tarballs/{fn}",
                            "shasum": hashlib.sha1(tgz).hexdigest(),
                            "integrity": "sha512-" + base64.b64encode(hashlib.sha512(tgz).digest()).decode()}}
                    body = json.dumps({"name": name, "dist-tags": tags, "versions": versions}).encode(); typ = "application/json"
                self.send_response(200); self.send_header("content-type", typ); self.send_header("content-length", str(len(body))); self.end_headers(); self.wfile.write(body)
            def do_POST(self):
                self.send_response(404); self.end_headers()
        self.http = http.server.ThreadingHTTPServer(("127.0.0.1", self.port), H)
        self.thread = threading.Thread(target=self.http.serve_forever, daemon=True); self.thread.start()
    def stop(self): self.http.shutdown()

class GitDaemon:
    def __init__(self):
        self.root = Path(tempfile.mkdtemp(prefix="pmgit-"))
        self.port = free_port(); self.proc = None
    def add_repo(self, name, commits, tags=None, extra_files=None):
        work = self.root / ("work-" + name); work.mkdir(parents=True)
        def g(*args, cwd=work):
            subprocess.run(["git", *args], cwd=cwd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        g("init", "-q", "-b", "main"); g("config", "user.email", "a@b"); g("config", "user.name", "a")
        for idx, files in enumerate(commits):
            for rel, body in files.items():
                p = work / rel; p.parent.mkdir(parents=True, exist_ok=True); p.write_text(body)
            g("add", "."); g("commit", "-qm", f"c{idx}")
            if tags and idx < len(tags) and tags[idx]: g("tag", tags[idx])
        bare = self.root / "repos" / (name + ".git"); bare.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["git", "clone", "-q", "--bare", str(work), str(bare)], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        return bare
    def start(self):
        base = self.root / "repos"; base.mkdir(exist_ok=True)
        self.proc = subprocess.Popen(["git", "daemon", "--reuseaddr", "--base-path=" + str(base), "--export-all",
                                      "--listen=127.0.0.1", "--port=" + str(self.port), str(base)],
                                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(0.7)
        return f"git://127.0.0.1:{self.port}"
    def stop(self):
        if self.proc:
            self.proc.terminate(); self.proc.wait()
        shutil.rmtree(self.root, ignore_errors=True)

class HttpGit:
    def __init__(self):
        self.root = Path(tempfile.mkdtemp(prefix="pmhttp-")); self.port = free_port()
        root = self.root
        class H(http.server.SimpleHTTPRequestHandler):
            def __init__(self, *a, **k): super().__init__(*a, directory=str(root), **k)
            def log_message(self, *a): pass
        self.http = http.server.ThreadingHTTPServer(("127.0.0.1", self.port), H)
        self.thread = threading.Thread(target=self.http.serve_forever, daemon=True); self.thread.start()
    def add_repo(self, name, files, tag):
        work = self.root / ("work-" + name); work.mkdir(parents=True)
        def g(*args, cwd=work):
            subprocess.run(["git", *args], cwd=cwd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        g("init", "-q", "-b", "main"); g("config", "user.email", "a@b"); g("config", "user.name", "a")
        for rel, body in files.items():
            p = work / rel; p.parent.mkdir(parents=True, exist_ok=True); p.write_text(body)
        g("add", "."); g("commit", "-qm", "one"); g("tag", tag)
        bare = self.root / (name + ".git"); bare.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["git", "clone", "-q", "--bare", str(work), str(bare)], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        g("update-server-info", cwd=bare)
        return f"http://127.0.0.1:{self.port}/{name}.git"
    def stop(self): self.http.shutdown(); shutil.rmtree(self.root, ignore_errors=True)

def write(path, body):
    path.parent.mkdir(parents=True, exist_ok=True); path.write_text(body); path.chmod(0o755)

class Fixture:
    def __init__(self, prefix="pmcli-"):
        self.root = Path(tempfile.mkdtemp(prefix=prefix)).resolve()
        self.agent = self.root / "agent"; self.work = self.root / "work"; self.bin = self.root / "bin"
        self.agent.mkdir(); self.work.mkdir(); self.bin.mkdir()
        self.calls = self.root / "calls.jsonl"
    def env(self, **extra):
        env = dict(_inherited(), HOME=str(self.root), PI_CODING_AGENT_DIR=str(self.agent),
                   npm_config_cache=str(self.root / "npm-cache"), npm_config_audit="false",
                   npm_config_fund="false", npm_config_update_notifier="false",
                   PI_SKIP_VERSION_CHECK="1", GIT_TERMINAL_PROMPT="0")
        env.pop("PI_OFFLINE", None)
        env.update({k: str(v) for k, v in extra.items()})
        env["PATH"] = str(self.bin) + os.pathsep + env.get("PATH", "")
        return env
    def run(self, binary, args, inp=None, timeout=120, **extra):
        p = subprocess.run([str(binary), *args], cwd=self.work, env=self.env(**extra), input=inp,
                           text=True, capture_output=True, timeout=timeout)
        return p
    def settings(self, data):
        (self.agent / "settings.json").write_text(json.dumps(data))
    def project_settings(self, data):
        p = self.work / ".pi" / "settings.json"; p.parent.mkdir(exist_ok=True); p.write_text(json.dumps(data))
    def wrapper(self, name, body):
        write(self.bin / name, "#!/usr/bin/env python3\n" + body)
    def log_wrapper(self, name, extra=""):
        self.wrapper(name, f"""import json,os,sys
from pathlib import Path
root=Path({str(self.root)!r})
with (root/'calls.jsonl').open('a') as f: f.write(json.dumps({{'cmd':Path(sys.argv[0]).name,'args':sys.argv[1:]}})+'\\n')
{extra}
""")
    def calls_list(self):
        if not self.calls.exists(): return []
        return [json.loads(x) for x in self.calls.read_text().splitlines() if x]
    def rpc_commands(self, binary, args, inp='{"type":"get_commands"}\n'):
        p = self.run(binary, ["--mode", "rpc", "--no-session", *args], inp=inp)
        cmds = []
        for line in p.stdout.splitlines():
            try: rec = json.loads(line)
            except Exception: continue
            if rec.get("command") == "get_commands" and rec.get("success"):
                cmds = [c.get("name") for c in rec["data"]["commands"]]
        records = []
        for line in p.stdout.splitlines():
            try: records.append(json.loads(line))
            except Exception: pass
        return {"code": p.returncode, "commands": cmds, "records": records, "stderr": p.stderr}
    def tree(self, root=None):
        root = root or self.root
        out = []
        for p in sorted((root).rglob("*")):
            if "npm-cache" in p.parts or ".git" in p.parts: continue
            out.append(str(p.relative_to(root)) + ("/" if p.is_dir() else ""))
        return out

def normalize(value, root):
    if isinstance(value, dict): return {k: normalize(v, root) for k, v in value.items()}
    if isinstance(value, list): return [normalize(v, root) for v in value]
    if not isinstance(value, str): return value
    s = value.replace(str(root), "<ROOT>")
    s = s.replace(str(root).replace("/private/var/", "/var/"), "<ROOT>")
    s = s.replace("/private/var/", "/var/")
    s = re.sub(r"\bin \d+(?:\.\d+)?(?:ms|s)\b", "in <TIME>", s)
    s = re.sub(r"\d{4}-\d\d-\d\dT\d\d[:_]\d\d[:_]\d\d(?:[._]\d+)?Z", "<TIMESTAMP>", s)
    s = re.sub(r"\b[0-9a-f]{7,40}\b", "<HASH>", s)
    s = re.sub(r"\(node:\d+\) ExperimentalWarning:.*?(\n|$)", "", s)
    s = re.sub(r"\(Use `node --trace-warnings .*?\)\n?", "", s)
    return s

def result(p):
    return {"code": p.returncode, "stdout": p.stdout, "stderr": p.stderr}

def scenarios(reg, git, httpgit, fixture):
    """Return {name: observables}. `fixture` is fresh for the binary."""
    f = fixture; out = {}
    npm_latest = "2.0.0"

    # 1. npmCommand argv for install, uninstall, bun, pnpm and corepack.
    f.settings({"npmCommand": ["mise", "exec", "node@20", "--", "npm"]})
    f.log_wrapper("mise"); f.log_wrapper("bun"); f.log_wrapper("pnpm"); f.log_wrapper("corepack")
    r = f.run(PI_OR_RUST, ["install", "npm:@scope/pkg"]); out["npm_install"] = result(r)
    r = f.run(PI_OR_RUST, ["remove", "npm:@scope/pkg"]); out["npm_remove"] = result(r)
    f.settings({"npmCommand": ["mise", "exec", "bun@1", "--", "bun"]})
    r = f.run(PI_OR_RUST, ["install", "npm:@scope/pkg"]); out["bun_install"] = result(r)
    f.settings({"npmCommand": ["pnpm"]})
    r = f.run(PI_OR_RUST, ["install", "npm:@scope/pkg"]); out["pnpm_install"] = result(r)
    f.settings({"npmCommand": ["corepack", "pnpm"]})
    r = f.run(PI_OR_RUST, ["install", "npm:@scope/pkg"]); out["corepack_install"] = result(r)
    out["argv_calls"] = f.calls_list()
    out["argv_settings"] = json.loads((f.agent / "settings.json").read_text())

    # 2. argv containing spaces, both executable and prefix.
    spaced = f.root / "space dir"
    spaced.mkdir()
    f.wrapper("../space dir/npm", f"""import json,sys
from pathlib import Path
root=Path({str(f.root)!r})
with (root/'calls.jsonl').open('a') as h: h.write(json.dumps({{'cmd':'space-npm','args':sys.argv[1:]}})+'\\n')
""")
    (f.calls).unlink(missing_ok=True)
    f.settings({"npmCommand": [str(spaced / "npm")]})
    r = f.run(PI_OR_RUST, ["install", "npm:spaced"]); out["space_install"] = result(r)
    out["space_calls"] = f.calls_list()

    # 3. Actual npm install/list/update/remove through the loopback registry.
    (f.calls).unlink(missing_ok=True)
    (f.agent / "settings.json").unlink(missing_ok=True)
    f.settings({})
    seq = []
    for args in (["install", "npm:example"], ["list"], ["update", "--extensions"], ["list"], ["remove", "npm:example"], ["list"]):
        r = f.run(PI_OR_RUST, args); seq.append({"args": args, **result(r)})
        if args == ["install", "npm:example"]:
            seq[-1]["manifest"] = (f.agent / "npm/node_modules/example/package.json").read_text()
            seq[-1]["scaffold"] = (f.agent / "npm/package.json").read_text()
    out["npm_lifecycle"] = seq
    out["npm_lifecycle_settings"] = json.loads((f.agent / "settings.json").read_text())

    # 4. Range, pinned mismatch, unpinned update.
    seq = []
    for installed, source in (("1.0.0", "npm:ex@^1.0.0"), ("0.9.0", "npm:ex@1.0.0"), ("1.0.0", "npm:ex")):
        shutil.rmtree(f.agent / "npm", ignore_errors=True)
        f.settings({"packages": [source]})
        pkg = f.agent / "npm/node_modules/ex"; pkg.mkdir(parents=True)
        (pkg / "package.json").write_text(json.dumps({"name": "ex", "version": installed}))
        rec = {"source": source, "before": installed}
        for args in (["update", "--extensions"], ["list"]):
            r = f.run(PI_OR_RUST, args); rec[args[0]] = result(r)
        rec["after"] = json.loads((pkg / "package.json").read_text())["version"]
        seq.append(rec)
    out["npm_updates"] = seq

    # 4b. A stale pinned npm install is reinstalled on explicit install.
    shutil.rmtree(f.agent / "npm", ignore_errors=True)
    f.settings({"packages": ["npm:ex@1.0.0"]})
    pkg = f.agent / "npm/node_modules/ex"; pkg.mkdir(parents=True)
    (pkg / "package.json").write_text(json.dumps({"name": "ex", "version": "0.9.0"}))
    installed = result(f.run(PI_OR_RUST, ["install", "npm:ex@1.0.0"]))
    out["pinned_install_reinstall"] = {
        **installed,
        "before": "0.9.0",
        "after": json.loads((pkg / "package.json").read_text())["version"],
        "settings": json.loads((f.agent / "settings.json").read_text()),
    }

    # 5. Current/newer versions are skipped; registry views are still consulted.
    f.settings({"packages": ["npm:cur", "npm:newer"]})
    for name, ver in (("cur", "2.0.0"), ("newer", "2.0.0")):
        p = f.agent / "npm/node_modules" / name; p.mkdir(parents=True); (p / "package.json").write_text(json.dumps({"name": name, "version": ver}))
    f.wrapper("npm", f"""import json,sys
from pathlib import Path
root=Path({str(f.root)!r})
with (root/'calls.jsonl').open('a') as h: h.write(json.dumps({{'cmd':'npm','args':sys.argv[1:]}})+'\\n')
if sys.argv[1:2]==['view']: print('"1.0.0"')
""")
    (f.calls).unlink(missing_ok=True)
    f.settings({"npmCommand": [str(f.bin / "npm")], "packages": ["npm:cur", "npm:newer"]})
    r = f.run(PI_OR_RUST, ["update", "--extensions"]); out["skip_update"] = result(r); out["skip_calls"] = sorted(f.calls_list(), key=lambda c: json.dumps(c, sort_keys=True))

    # 5b. Project-scoped updates use the same skip rule.
    (f.calls).unlink(missing_ok=True)
    f.project_settings({"packages": ["npm:example@^1.0.0"]})
    project_pkg = f.work / ".pi/npm/node_modules/example"; project_pkg.mkdir(parents=True)
    (project_pkg / "package.json").write_text(json.dumps({"name": "example", "version": "1.3.1"}))
    f.wrapper("npm", f"""import json,sys
from pathlib import Path
root=Path({str(f.root)!r})
with (root/'calls.jsonl').open('a') as h: h.write(json.dumps({{'cmd':'npm','args':sys.argv[1:]}})+'\n')
if sys.argv[1:2]==['view']: print('"1.3.1"')
""")
    f.settings({"npmCommand": [str(f.bin / "npm")]})
    r = f.run(PI_OR_RUST, ["update", "--extensions", "--approve"])
    out["project_skip_update"] = {**result(r), "calls": sorted(f.calls_list(), key=lambda c: json.dumps(c, sort_keys=True))}

    # 5c. Resolving an installed unpinned package does not query npm.
    (f.calls).unlink(missing_ok=True)
    f.project_settings({})
    managed = f.agent / "npm/node_modules/example"; shutil.rmtree(managed.parent, ignore_errors=True); managed.mkdir(parents=True)
    (managed / "package.json").write_text(json.dumps({"name": "example", "version": "1.0.0"}))
    (managed / "extensions").mkdir(); (managed / "extensions/index.ts").write_text("export default function(){};")
    f.settings({"npmCommand": [str(f.bin / "npm")], "packages": ["npm:example@^1.0.0"]})
    out["resolve_no_view"] = {**f.rpc_commands(PI_OR_RUST, ["--approve"]), "calls": f.calls_list()}

    # 5d. Offline updates make no registry calls.
    (f.calls).unlink(missing_ok=True)
    r = f.run(PI_OR_RUST, ["update", "--extensions"], PI_OFFLINE="1")
    out["offline_update"] = {**result(r), "calls": f.calls_list()}

    # 6. Legacy pnpm list path and malformed list handling.
    (f.calls).unlink(missing_ok=True)
    legacy = f.root / "legacy/node_modules/legacy-pkg"; legacy.mkdir(parents=True)
    (legacy / "package.json").write_text(json.dumps({"name": "legacy-pkg", "version": "1.0.0"}))
    (legacy / "extensions").mkdir(); (legacy / "extensions/index.ts").write_text("export default function(){};")
    f.wrapper("pnpm", f"""import json,sys
from pathlib import Path
root=Path({str(f.root)!r})
args=sys.argv[1:]
with (root/'calls.jsonl').open('a') as h: h.write(json.dumps({{'cmd':'pnpm','args':args}})+'\\n')
if args[:5]==['list','-g','--depth','0','--json']:
    print(json.dumps([{{'path':str(root/'legacy'),'dependencies':{{'legacy-pkg':{{'version':'1.0.0','path':str(root/'legacy/node_modules/legacy-pkg')}}}}}}]))
elif args[:2]==['root','-g']: print(root/'legacy')
""")
    f.settings({"npmCommand": [str(f.bin / "pnpm")], "packages": ["npm:legacy-pkg"]})
    out["legacy_list"] = result(f.run(PI_OR_RUST, ["list"]))
    out["legacy_rpc"] = f.rpc_commands(PI_OR_RUST, [])
    (f.calls).unlink(missing_ok=True)
    f.wrapper("pnpm", f"""import json,sys
from pathlib import Path
root=Path({str(f.root)!r})
args=sys.argv[1:]
with (root/'calls.jsonl').open('a') as h: h.write(json.dumps({{'cmd':'pnpm','args':args}})+'\\n')
if args[:5]==['list','-g','--depth','0','--json']: print('not json')
elif args[:2]==['root','-g']: print(root/'legacy')
""")
    out["legacy_malformed"] = result(f.run(PI_OR_RUST, ["list"]))
    out["legacy_malformed_calls"] = [c for c in f.calls_list() if c["args"][:2] == ["root", "-g"]]

    # 7. Wrapped pnpm finds the same legacy path.
    (f.calls).unlink(missing_ok=True)
    f.wrapper("mise", f"""import json,sys,subprocess,os
from pathlib import Path
root=Path({str(f.root)!r})
args=sys.argv[1:]
with (root/'calls.jsonl').open('a') as h: h.write(json.dumps({{'cmd':'mise','args':args}})+'\\n')
if '--' in args:
    p=subprocess.run([str(root/'bin/pnpm'),*args[args.index('--')+1:]],text=True,capture_output=True)
    sys.stdout.write(p.stdout); sys.stderr.write(p.stderr); raise SystemExit(p.returncode)
""")
    f.settings({"npmCommand": [str(f.bin / "mise"), "exec", "node@20", "--", "pnpm"], "packages": ["npm:legacy-pkg"]})
    out["legacy_wrapped"] = result(f.run(PI_OR_RUST, ["list"]))
    out["legacy_wrapped_calls"] = [c for c in f.calls_list() if "--prefix" in c["args"] or c["args"][:2] == ["root", "-g"]]

    # 8. Migrate a legacy pnpm install into the managed root during update.
    managed = f.agent / "npm/node_modules/legacy-pkg"
    f.wrapper("pnpm", f"""import json,sys
from pathlib import Path
root=Path({str(f.root)!r})
args=sys.argv[1:]
with (root/'calls.jsonl').open('a') as h: h.write(json.dumps({{'cmd':'pnpm','args':args}})+'\\n')
if args[:5]==['list','-g','--depth','0','--json']:
    print(json.dumps([{{'path':str(root/'legacy'),'dependencies':{{'legacy-pkg':{{'version':'1.0.0','path':str(root/'legacy/node_modules/legacy-pkg')}}}}}}]))
elif args[:1]==['install']:
    p=root/'agent/npm/node_modules/legacy-pkg'; p.mkdir(parents=True,exist_ok=True); (p/'package.json').write_text(json.dumps({{'name':'legacy-pkg','version':'2.0.0'}}))
elif args[:2]==['root','-g']: print(root/'legacy')
""")
    (f.calls).unlink(missing_ok=True)
    f.settings({"npmCommand": [str(f.bin / "pnpm")], "packages": ["npm:legacy-pkg"]})
    seq = [result(f.run(PI_OR_RUST, ["list"])), result(f.run(PI_OR_RUST, ["update", "--extensions"])), result(f.run(PI_OR_RUST, ["list"]))]
    out["legacy_migrate"] = {"seq": seq, "calls": [c for c in f.calls_list() if "--prefix" in c["args"]], "managed": json.loads(managed.joinpath("package.json").read_text()) if managed.joinpath("package.json").exists() else None}

    # 9. Prefix suggestions for update and install-like resolution.
    f.settings({"packages": ["npm:example", "git:github.com/example/repo"]})
    out["suggest_npm"] = result(f.run(PI_OR_RUST, ["update", "example"]))
    out["suggest_git"] = result(f.run(PI_OR_RUST, ["update", "github.com/example/repo"]))

    # 10. Offline resolve of missing packages and offline update make no calls.
    (f.calls).unlink(missing_ok=True)
    f.settings({"npmCommand": [str(f.bin / "npm")], "packages": ["npm:missing-package", "git:github.com/example/missing-repo"]})
    out["offline_resolve"] = f.rpc_commands(PI_OR_RUST, ["--offline"])
    out["offline_calls"] = f.calls_list()
    return out

def git_scenarios(reg, git, httpgit, f):
    out = {}
    base = git.start()
    repo = "org/repo"
    url = f"{base}/{repo}"
    # 11. Pinned then unpinned reconciliation of an existing checkout.
    f.settings({})
    seq = []
    for args in (["install", f"git:{url}@v1"], ["install", f"git:{url}@v2"], ["install", f"git:{url}"]):
        r = f.run(PI_OR_RUST, args); rec = {"args": args, **result(r)}
        checkout = f.agent / "git/127.0.0.1/org/repo"
        rec["sample"] = (checkout / "sample").read_text() if (checkout / "sample").exists() else None
        rec["settings"] = json.loads((f.agent / "settings.json").read_text())
        seq.append(rec)
    out["git_reconcile"] = seq
    # Remote gains a commit; the next install without a ref must fetch/reset/clean.
    (git.root / "work-org").mkdir(exist_ok=True)
    add = git.root / "work-add"; add.mkdir(exist_ok=True)
    # Use the existing checkout's remote by pushing from a temporary clone.
    clone = git.root / "push-clone"; shutil.rmtree(clone, ignore_errors=True)
    subprocess.run(["git", "clone", "-q", str(git.root / "repos/org/repo.git"), str(clone)], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    subprocess.run(["git", "config", "user.email", "a@b"], cwd=clone, check=True); subprocess.run(["git", "config", "user.name", "a"], cwd=clone, check=True)
    new_sample = "three" if (clone / "sample").read_text() != "three" else "four"
    (clone / "sample").write_text(new_sample); subprocess.run(["git", "commit", "-qam", new_sample], cwd=clone, check=True)
    subprocess.run(["git", "push", "-q", "origin", "main"], cwd=clone, check=True)
    checkout = f.agent / "git/127.0.0.1/org/repo"; before = (checkout / "sample").read_text(); (checkout / "untracked").write_text("stale")
    r = f.run(PI_OR_RUST, ["install", f"git:{url}"]); out["git_unpinned_fetch"] = {**result(r), "changed": (checkout / "sample").read_text() != before, "untracked": (checkout / "untracked").exists(), "sample": (checkout / "sample").read_text()}

    # 12. Clone and dependency-install failures prune managed directories.
    temp = f.root / "missing"; (f.calls).unlink(missing_ok=True)
    bad = f"git:git://127.0.0.1:1/org/missing"
    r = f.run(PI_OR_RUST, ["install", bad]); out["git_clone_failure"] = {**result(r), "tree": f.tree(f.agent / "git")}
    f.wrapper("npm", f"""import sys
raise SystemExit(7)
""")
    dep_url = f"{base}/org/depfail"
    f.settings({"npmCommand": [str(f.bin / "npm")], "packages": []})
    r = f.run(PI_OR_RUST, ["install", f"git:{dep_url}"])
    out["git_dep_failure"] = {**result(r), "tree": f.tree(f.agent / "git"),
                              "matched": [c for c in f.calls_list() if c["cmd"] == "npm" and c["args"] == ["install", "--omit=dev", "--legacy-peer-deps"]],
                              "calls": f.calls_list()}

    # 13. Dependency repair while the checkout is current preserves untracked files.
    clean_root = f.root / "clean"; clean_root.mkdir()
    (f.calls).unlink(missing_ok=True)
    f.wrapper("npm", f"""import json,sys
from pathlib import Path
root=Path({str(f.root)!r})
with (root/'calls.jsonl').open('a') as h: h.write(json.dumps({{'cmd':'npm','args':sys.argv[1:]}})+'\\n')
p=Path.cwd()/'node_modules'/'dep'; p.mkdir(parents=True,exist_ok=True); (p/'package.json').write_text(json.dumps({{'name':'dep','version':'1.0.0'}}))
""")
    repair_url = f"{base}/org/repair"
    f.settings({"npmCommand": [str(f.bin / "npm")], "packages": [f"git:{repair_url}"]})
    out["repair_install"] = result(f.run(PI_OR_RUST, ["install", f"git:{repair_url}"]))
    checkout = f.agent / "git/127.0.0.1/org/repair"
    shutil.rmtree(checkout / "node_modules", ignore_errors=True); (checkout / "untracked").write_text("keep")
    (f.calls).unlink(missing_ok=True)
    r = f.run(PI_OR_RUST, ["update", "--extensions"])
    out["repair_update"] = {**result(r), "deps": (checkout / "node_modules/dep/package.json").exists(), "untracked": (checkout / "untracked").exists(), "calls": f.calls_list()}

    # 13b. Bun and pnpm dependency installs use their peer-suppression argv.
    for tool, repo_name, expected in (
        ("bun", "org/depbun", ["install", "--omit=dev", "--omit=peer"]),
        ("pnpm", "org/deppnpm", ["install", "--prod", "--config.auto-install-peers=false",
                                 "--config.strict-peer-dependencies=false", "--config.strict-dep-builds=false"]),
    ):
        f.wrapper(tool, f"""import json,sys
from pathlib import Path
root=Path({str(f.root)!r})
with (root/'calls.jsonl').open('a') as h: h.write(json.dumps({{'cmd':'{tool}','args':sys.argv[1:]}})+'\n')
if sys.argv[1:2]==['install']:
    p=Path.cwd()/'node_modules/dep'; p.mkdir(parents=True,exist_ok=True); (p/'package.json').write_text(json.dumps({{'name':'dep','version':'1.0.0'}}))
""")
        (f.calls).unlink(missing_ok=True)
        dep_url = f"{base}/{repo_name}"
        f.settings({"npmCommand": [str(f.bin / tool)], "packages": []})
        r = f.run(PI_OR_RUST, ["install", f"git:{dep_url}"])
        matched = [c for c in f.calls_list() if c["cmd"] == tool and c["args"] == expected]
        out[f"git_dep_{tool}"] = {**result(r), "matched": matched, "calls": f.calls_list()}

    # 13c. Updating git dependencies through a wrapped pnpm keeps peer suppression.
    upd_url = f"{base}/org/updpnpm"
    f.wrapper("pnpm", f"""import json,os,sys
from pathlib import Path
root=Path({str(f.root)!r})
with (root/'calls.jsonl').open('a') as h: h.write(json.dumps({{'cmd':'pnpm','args':sys.argv[1:]}})+'\n')
if sys.argv[1:2]==['install']:
    p=Path.cwd()/'node_modules/dep'; p.mkdir(parents=True,exist_ok=True); (p/'package.json').write_text(json.dumps({{'name':'dep','version':'1.0.0'}}))
""")
    f.wrapper("mise", f"""import json,subprocess,sys
from pathlib import Path
root=Path({str(f.root)!r})
args=sys.argv[1:]
with (root/'calls.jsonl').open('a') as h: h.write(json.dumps({{'cmd':'mise','args':args}})+'\n')
if '--' in args:
    p=subprocess.run([str(root/'bin/pnpm'),*args[args.index('--')+1:]],text=True,capture_output=True)
    sys.stdout.write(p.stdout); sys.stderr.write(p.stderr); raise SystemExit(p.returncode)
""")
    f.settings({"npmCommand": [str(f.bin / "mise"), "exec", "node@20", "--", "pnpm"], "packages": []})
    install = f.run(PI_OR_RUST, ["install", f"git:{upd_url}"]); upd_checkout = f.agent / "git/127.0.0.1/org/updpnpm"
    shutil.rmtree(upd_checkout / "node_modules", ignore_errors=True); (f.calls).unlink(missing_ok=True)
    update = f.run(PI_OR_RUST, ["update", "--extensions"])
    expected = ["exec", "node@20", "--", "pnpm", "install", "--prod", "--config.auto-install-peers=false",
                "--config.strict-peer-dependencies=false", "--config.strict-dep-builds=false"]
    out["update_git_dep_pnpm"] = {**result(update), "install": result(install),
                                  "deps": (upd_checkout / "node_modules/dep/package.json").exists(),
                                  "matched": [c for c in f.calls_list() if c["cmd"] == "mise" and c["args"] == expected],
                                  "calls": f.calls_list()}

    # 14. A failed clean still repairs dependencies before returning the error.
    fail_url = f"{base}/org/cleanfail"
    f.settings({"npmCommand": [str(f.bin / "npm")], "packages": [f"git:{fail_url}"]})
    out["cleanfail_install"] = result(f.run(PI_OR_RUST, ["install", f"git:{fail_url}"]))
    checkout = f.agent / "git/127.0.0.1/org/cleanfail"
    shutil.rmtree(checkout / "node_modules", ignore_errors=True)
    locked = checkout / "locked"; locked.mkdir(exist_ok=True); (locked / "x").write_text("x"); locked.chmod(0)
    (f.calls).unlink(missing_ok=True)
    try:
        r = f.run(PI_OR_RUST, ["update", "--extensions"])
        out["cleanfail_update"] = {**result(r), "deps": (checkout / "node_modules/dep/package.json").exists(), "calls": f.calls_list()}
    finally:
        locked.chmod(0o700)

    # 15. A bare HTTP Git URL is recognized without git: prefix.
    http_url = f"http://127.0.0.1:{httpgit.port}/org/httprepo.git"
    r = f.run(PI_OR_RUST, ["install", f"git:{http_url}@v1"])
    out["http_install"] = {**result(r), "tree": f.tree(f.agent / "git/127.0.0.1/org/httprepo"), "settings": json.loads((f.agent / "settings.json").read_text())}

    # 16. An https GitHub URL with no source prefix is cloned as a git package.
    bare = git.root / "repos/org/repo.git"
    (f.root / ".gitconfig").write_text(f'[url "file://{bare}"]\n\tinsteadOf = https://github.com/example/repo\n')
    f.settings({})
    github = "https://github.com/example/repo@v1"
    r = f.run(PI_OR_RUST, ["install", github]); gh_checkout = f.agent / "git/github.com/example/repo"
    out["github_no_prefix"] = {**result(r), "sample": (gh_checkout / "sample").read_text(),
                               "tree": f.tree(gh_checkout), "settings": json.loads((f.agent / "settings.json").read_text())}

    # 17. Temporary git sources use per-ref checkouts, skip refresh offline and replace on ref change.
    f.settings({})
    temp_bare = git.root / "repos/org/tempchange.git"
    (f.root / ".gitconfig").write_text(f'[url "file://{temp_bare}"]\n\tinsteadOf = https://github.com/example/tempchange\n')
    def temp_path(path, ref=None):
        key = f"git-github.com-{path}" + (f"@{ref}" if ref else "")
        return f.agent / "tmp/extensions/git-github.com" / hashlib.sha256(key.encode()).hexdigest()[:8] / path
    def temp_checkout(path, ref=None):
        dst = temp_path(path, ref); dst.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["git", "clone", "-q", "--branch", ref or "v1", str(temp_bare), str(dst)], check=True)
        (dst / "index.ts").write_text('export default function(pi){pi.registerCommand("temp-old",{description:"temp",handler:async()=>{}});}')
        return dst
    (f.calls).unlink(missing_ok=True)
    offline_path = temp_path("example/tempchange")
    temp_checkout("example/tempchange")
    real_git = shutil.which("git")
    f.wrapper("git", f"""import json,os,subprocess,sys
from pathlib import Path
root=Path({str(f.root)!r})
with (root/'calls.jsonl').open('a') as h: h.write(json.dumps({{'cmd':'git','args':sys.argv[1:]}})); h.write(chr(10))
raise SystemExit(99)
""")
    out["temp_git_offline"] = {**f.rpc_commands(PI_OR_RUST, ["--offline", "--extension", "git:github.com/example/tempchange"]),
                               "calls": f.calls_list(), "path": str(offline_path)}
    # Allow the next scenario to clone, while still logging every Git invocation.
    f.wrapper("git", f"""import json,os,subprocess,sys
from pathlib import Path
root=Path({str(f.root)!r})
with (root/'calls.jsonl').open('a') as h: h.write(json.dumps({{'cmd':'git','args':sys.argv[1:]}})); h.write(chr(10))
p=subprocess.run([{real_git!r},*sys.argv[1:]],text=True,capture_output=True)
sys.stdout.write(p.stdout); sys.stderr.write(p.stderr); raise SystemExit(p.returncode)
""")
    old_path = temp_checkout("example/tempchange", "v1")
    (f.calls).unlink(missing_ok=True)
    out["temp_git_ref_change"] = {**f.rpc_commands(PI_OR_RUST, ["--extension", "git:github.com/example/tempchange@v2", "--approve"]),
                                  "old_path": str(old_path), "new_path": str(temp_path("example/tempchange", "v2")),
                                  "new_exists": temp_path("example/tempchange", "v2").is_dir(), "calls": f.calls_list()}
    return out

def reset_git_repo(git):
    shutil.rmtree(git.root / "work-org", ignore_errors=True)
    shutil.rmtree(git.root / "push-clone", ignore_errors=True)
    shutil.rmtree(git.root / "repos", ignore_errors=True)
    git.add_repo("org/repo", [
        {"package.json": json.dumps({"name": "repo", "version": "1.0.0", "pi": {"extensions": ["./index.ts"]}}), "index.ts": "export default function(){};", "sample": "one"},
        {"sample": "two"},
    ], tags=["v1", "v2"])
    git.add_repo("org/depfail", [{"package.json": json.dumps({"name": "depfail", "version": "1.0.0", "dependencies": {"dep": "1.0.0"}})}])
    git.add_repo("org/repair", [{"package.json": json.dumps({"name": "repair", "version": "1.0.0", "dependencies": {"dep": "1.0.0"}})}])
    git.add_repo("org/cleanfail", [{"package.json": json.dumps({"name": "cleanfail", "version": "1.0.0", "dependencies": {"dep": "1.0.0"}}), "sample": "one"},
                     {"sample": "two"}])
    git.add_repo("org/depbun", [{"package.json": json.dumps({"name": "depbun", "version": "1.0.0", "dependencies": {"dep": "1.0.0"}})}])
    git.add_repo("org/deppnpm", [{"package.json": json.dumps({"name": "deppnpm", "version": "1.0.0", "dependencies": {"dep": "1.0.0"}})}])
    git.add_repo("org/updpnpm", [{"package.json": json.dumps({"name": "updpnpm", "version": "1.0.0", "dependencies": {"dep": "1.0.0"}})}])
    git.add_repo("org/tempchange", [
        {"package.json": json.dumps({"name": "tempchange", "version": "1.0.0", "type": "module", "pi": {"extensions": ["./index.ts"]}}), "index.ts": 'export default function(pi){pi.registerCommand("temp-new",{description:"temp",handler:async()=>{}});}', "sample": "one"},
        {"sample": "two"},
    ], tags=["v1", "v2"])

def run_one(binary, reg, git, httpgit):
    global PI_OR_RUST
    PI_OR_RUST = binary
    f = Fixture()
    roots = []
    try:
        out = {}
        first = scenarios(reg, git, httpgit, f)
        roots.append(f.root)
        first = normalize(first, f.root)
        # Fresh fixture for destructive Git scenarios.
        shutil.rmtree(f.root, ignore_errors=True)
        f = Fixture()
        reset_git_repo(git)
        second = git_scenarios(reg, git, httpgit, f)
        roots.append(f.root)
        second = normalize(second, f.root)
        out = {**first, **second}
        return out
    finally:
        # clean read-only fixture leftovers
        for p in f.root.rglob("*"):
            try:
                if p.is_dir(): p.chmod(0o700)
            except Exception: pass
        shutil.rmtree(f.root, ignore_errors=True)

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--pi", default=DEFAULT_PI, help="official Pi 1.0.0 binary")
    ap.add_argument("--rust", default=DEFAULT_RUST, help="Rust pi-port binary")
    ap.add_argument("--json", default=None)
    args = ap.parse_args()
    packages = {
        "example": {"1.0.0": {"package.json": json.dumps({"name": "example", "version": "1.0.0", "pi": {"extensions": ["./index.ts"]}}), "index.ts": "export default function(){}"},
                     "1.1.0": {"package.json": json.dumps({"name": "example", "version": "1.1.0", "pi": {"extensions": ["./index.ts"]}}), "index.ts": "export default function(){}"}},
        "ex": {v: {"package.json": json.dumps({"name": "ex", "version": v, "pi": {"extensions": ["./index.ts"]}}), "index.ts": "export default function(){}"} for v in ("1.0.0", "1.1.0", "2.0.0")},
    }
    reg = Registry(packages); git = GitDaemon(); httpgit = HttpGit()
    try:
        git.add_repo("org/repo", [
            {"package.json": json.dumps({"name": "repo", "version": "1.0.0", "pi": {"extensions": ["./index.ts"]}}), "index.ts": "export default function(){};", "sample": "one"},
            {"sample": "two"},
        ], tags=["v1", "v2"])
        git.add_repo("org/depfail", [{"package.json": json.dumps({"name": "depfail", "version": "1.0.0", "dependencies": {"dep": "1.0.0"}})}])
        git.add_repo("org/repair", [{"package.json": json.dumps({"name": "repair", "version": "1.0.0", "dependencies": {"dep": "1.0.0"}})}])
        git.add_repo("org/cleanfail", [{"package.json": json.dumps({"name": "cleanfail", "version": "1.0.0", "dependencies": {"dep": "1.0.0"}}), "sample": "one"},
                         {"sample": "two"}])
        git.add_repo("org/depbun", [{"package.json": json.dumps({"name": "depbun", "version": "1.0.0", "dependencies": {"dep": "1.0.0"}})}])
        git.add_repo("org/deppnpm", [{"package.json": json.dumps({"name": "deppnpm", "version": "1.0.0", "dependencies": {"dep": "1.0.0"}})}])
        git.add_repo("org/updpnpm", [{"package.json": json.dumps({"name": "updpnpm", "version": "1.0.0", "dependencies": {"dep": "1.0.0"}})}])
        git.add_repo("org/tempchange", [
            {"package.json": json.dumps({"name": "tempchange", "version": "1.0.0", "type": "module", "pi": {"extensions": ["./index.ts"]}}), "index.ts": 'export default function(pi){pi.registerCommand("temp-new",{description:"temp",handler:async()=>{}});}', "sample": "one"},
            {"sample": "two"},
        ], tags=["v1", "v2"])
        git.start()
        httpgit.add_repo("org/httprepo", {"package.json": json.dumps({"name": "httprepo", "version": "1.0.0", "pi": {"extensions": ["./index.ts"]}}), "index.ts": "export default function(){};"}, "v1")
        started = time.time()
        pi = run_one(Path(args.pi), reg, git, httpgit)
        rust = run_one(Path(args.rust), reg, git, httpgit)
        elapsed = round(time.time() - started, 2)
        names = sorted(set(pi) | set(rust)); checks = {}
        for name in names:
            checks[name] = {"match": pi.get(name) == rust.get(name), "pi": pi.get(name), "rust": rust.get(name)}
        passed = sum(1 for c in checks.values() if c["match"])
        report = {"pi": str(args.pi), "rust": str(args.rust), "elapsed_s": elapsed, "scenarios": checks,
                  "summary": {"total": len(checks), "passed": passed, "failed": len(checks) - passed}}
        for name, c in checks.items():
            print(("PASS " if c["match"] else "DIFF ") + name)
            if not c["match"]:
                print("  PI  :", json.dumps(c["pi"], indent=2, sort_keys=True)[:6000])
                print("  RUST:", json.dumps(c["rust"], indent=2, sort_keys=True)[:6000])
        print(f"RESULT: {'PASS' if passed == len(checks) else 'FAIL'} ({passed}/{len(checks)}) in {elapsed}s")
        if args.json:
            Path(args.json).write_text(json.dumps(report, indent=2))
        return 0 if passed == len(checks) else 1
    finally:
        reg.stop(); git.stop(); httpgit.stop()

if __name__ == "__main__":
    sys.exit(main())
