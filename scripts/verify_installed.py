#!/usr/bin/env python3
"""Clean-install verification for one staged typo archive.

Usage:
  python3 scripts/verify_installed.py dist/typo-0.1.0-<target>.tar.gz \
    [--reference /path/to/pi-v1.0.0] [--keep]

Extracts to a fresh temp dir (no prior profile), then from the installed
binary alone checks: archive hash vs .sha256/manifest, ownership notices,
advertised docs paths exist, --version == Cargo version, --help, and —
via the executable-level fixture in tests/reference/package-docs.py logic
re-implemented here — path discovery, system-prompt docs section, token
estimate (Pi heuristic: ceil(UTF-16 units/4)) and login help. When
--reference is given the docs section and full prompt must match Pi after
normalizing only install path and product name. Loopback only; no network.
"""
import argparse, hashlib, json, os, shutil, subprocess, sys, tarfile, tempfile, zipfile
from pathlib import Path

MODELS = {"providers": {"local": {"api": "openai-completions",
          "baseUrl": "http://127.0.0.1:9/v1", "apiKey": "fixture-synthetic",
          "models": [{"id": "small", "contextWindow": 20000, "maxTokens": 1024}]}}}
KEYLESS = {"providers": {"local": {"api": "openai-completions",
           "baseUrl": "http://127.0.0.1:9/v1",
           "models": [{"id": "small", "contextWindow": 20000, "maxTokens": 1024}]}}}

def sha256_file(p):
    d = hashlib.sha256()
    with open(p, "rb") as h:
        for c in iter(lambda: h.read(1 << 20), b""):
            d.update(c)
    return d.hexdigest()

def tokens(text):
    units = len(text.encode("utf-16-le")) // 2
    return -(-units // 4), units

def run(binary, root, models=MODELS, env_extra=None, require_system=True, work=None):
    agent, work = root / "agent", work or (root / "work")
    agent.mkdir(parents=True, exist_ok=True); work.mkdir(parents=True, exist_ok=True)
    (agent / "models.json").write_text(json.dumps(models))
    (agent / "settings.json").write_text(json.dumps({"retry": {"enabled": False}}))
    session = root / "session.jsonl"
    env = dict(os.environ, HOME=str(root), PI_CODING_AGENT_DIR=str(agent),
               PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
    env.pop("PI_PACKAGE_DIR", None)
    if env_extra: env.update(env_extra)
    proc = subprocess.run(
        [str(binary), "--provider", "local", "--model", "small",
         "--tools", "read,bash,edit,write", "--no-context-files",
         "--session", str(session), "--mode", "json", "hello"],
        cwd=work, env=env, stdin=subprocess.DEVNULL, capture_output=True,
        text=True, encoding="utf-8", timeout=30,
    )
    system = None
    for line in proc.stdout.splitlines():
        if not line.startswith("{"):
            continue
        event = json.loads(line)
        message = event.get("message") or {}
        if event.get("type") == "message_start" and message.get("role") == "system":
            system = message
            break
    if require_system:
        assert system is not None, f"no system event: {proc.stdout} {proc.stderr}"
    return system, proc.stdout + proc.stderr

def rendered(s): return "\n\n".join(v for v in s["sections"].values() if isinstance(v, str))
def docs_body(s):
    d = s["sections"]["docs"]; assert d.startswith("<docs>\n") and d.endswith("\n</docs>")
    return d[len("<docs>\n"):-len("\n</docs>")]
def normalize(text, pkg):
    for v in {str(pkg), os.path.realpath(pkg)}: text = text.replace(v, "$PKG")
    return text.replace("operating inside Typo,", "operating inside pi,")
def login_help(out):
    i = out.find("No API key found for local."); assert i >= 0, out[-800:]
    return out[i:].splitlines()[3:5]

def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("archive", type=Path)
    ap.add_argument("--reference", type=Path, default=None)
    ap.add_argument("--expected-version", default=None)
    ap.add_argument("--keep", action="store_true")
    args = ap.parse_args()
    archive = args.archive.resolve()
    failures = []
    def check(name, ok, detail=""):
        print(f"{'PASS' if ok else 'FAIL'}  {name} — {detail}")
        if not ok: failures.append(name)
    # Hash / manifest binding
    sidecar = Path(str(archive) + ".sha256")
    check("archive checksum is present", sidecar.is_file(), str(sidecar))
    if sidecar.is_file():
        want = sidecar.read_text().split()[0]
        check("archive sha256 matches .sha256", sha256_file(archive) == want, want)
    # manifest is named after the archive stem (typo-<v>-<target>.manifest.json)
    stem = archive.name[:-len(".tar.gz")] if archive.name.endswith(".tar.gz") else archive.stem
    manifest_path = archive.parent / (stem + ".manifest.json")
    manifest = json.loads(manifest_path.read_text()) if manifest_path.is_file() else None
    check("manifest is present", bool(manifest), str(manifest_path))
    if manifest: check("manifest sha256 matches archive", manifest["sha256"] == sha256_file(archive), manifest["sha256"])
    tmp = Path(tempfile.mkdtemp(prefix="pi-clean-install-"))
    try:
        if archive.suffix == ".zip" or archive.name.endswith(".zip"):
            with zipfile.ZipFile(archive) as z: z.extractall(tmp)
        else:
            with tarfile.open(archive) as t: t.extractall(tmp)
        roots = [p for p in tmp.iterdir() if p.is_dir()]
        assert len(roots) == 1, roots
        pkg = roots[0]
        exe_name = "typo.exe" if (pkg / "bin/typo.exe").exists() else "typo"
        binary = pkg / "bin" / exe_name
        check("installed binary exists", binary.is_file(), str(binary))
        for rel in ("LICENSE", "LICENSE.pi", "LICENSE.get-east-asian-width", "NOTICE", "README.md", "README.typo.md", "CHANGELOG.md", "CHANGELOG.typo.md", "docs", "examples"):
            check(f"staged {rel}", (pkg / rel).exists(), rel)
        notice = (pkg / "NOTICE").read_text() if (pkg / "NOTICE").is_file() else ""
        check("NOTICE ownership", "dennisonbertram" in notice and "Mario Zechner" in notice, "NOTICE")
        check("LICENSE is project MIT", "dennisonbertram" in (pkg / "LICENSE").read_text(), "LICENSE")
        check("LICENSE.pi is upstream MIT", "Mario Zechner" in (pkg / "LICENSE.pi").read_text(), "LICENSE.pi")
        if manifest:
            bad = [f["path"] for f in manifest["files"]
                   if sha256_file(pkg / f["path"]) != f["sha256"]]
            check("all manifest file hashes match", not bad, f"mismatched={bad[:3]}")
        # version / help from the installed artifact only
        env = dict(os.environ, HOME=str(tmp / "home"), PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
        (tmp / "home").mkdir(exist_ok=True)
        v = subprocess.run([str(binary), "--version"], capture_output=True, text=True, env=env, timeout=15)
        version = v.stdout.strip()
        expected = args.expected_version or (manifest or {}).get("version")
        check("--version", v.returncode == 0 and version == expected, version)
        h = subprocess.run([str(binary), "--help"], capture_output=True, text=True, env=env, timeout=15, cwd=tmp)
        check("--help exit 0 with Usage", h.returncode == 0 and "Usage" in h.stdout,
              f"exit={h.returncode} bytes={len(h.stdout)}")
        # path discovery + prompt + tokens from installed bin/ layout
        system, _ = run(binary, tmp / "run-installed")
        body = docs_body(system)
        check("bin/ layout discovers staged docs",
              f"- Main documentation: {pkg / 'README.md'}" in body, body.splitlines()[1] if len(body.splitlines()) > 1 else body)
        for line in body.splitlines():
            if line.startswith(("- Main documentation: ", "- Additional docs: ", "- Examples: ")):
                p = line.split(": ", 1)[1].split(" (")[0]
                check(f"advertised path exists: {p}", Path(p).exists(), p)
        raw, units = tokens(rendered(system))
        print(f"INFO  installed prompt tokens={raw} utf16={units}")
        _, out = run(binary, tmp / "run-login", models=KEYLESS, require_system=False)
        check("login help uses staged docs",
              login_help(out) == [f"  {pkg / 'docs' / name}" for name in ("providers.md", "models.md")],
              str(login_help(out)))
        if args.reference:
            # Same cwd for both binaries: the prompt embeds <cwd>, so a
            # shared work dir is required for a token-exact comparison.
            ref_system, _ = run(args.reference, tmp / "run-ref",
                                env_extra={"PI_PACKAGE_DIR": str(pkg)},
                                work=tmp / "run-installed" / "work")
            # Reference pointed at the same staged package: sections must match.
            check("docs section matches Pi (same package)",
                  normalize(docs_body(ref_system), pkg) == normalize(body, pkg), "docs")
            check("normalized system prompt matches Pi",
                  normalize(rendered(ref_system), pkg) == normalize(rendered(system), pkg), "full prompt")
            rn, _ = tokens(normalize(rendered(ref_system), pkg))
            cn, _ = tokens(normalize(rendered(system), pkg))
            check("normalized prompt token estimate matches Pi", rn == cn, f"pi={rn} rust={cn}")
            print(f"INFO  reference tokens normalized={rn} candidate normalized={cn}")
        # A standalone binary without staged docs beside it omits nonexistent
        # file paths and falls back to the built-in Typo guide.
        alone = tmp / "alone"; alone.mkdir(); shutil.copy2(binary, alone / exe_name)
        s2, _ = run(alone / exe_name, tmp / "run-alone")
        alone_docs = docs_body(s2)
        check("standalone resolves built-in guide without broken doc paths",
              "Typo guide (built in" in alone_docs and "- Main documentation:" not in alone_docs,
              alone_docs[:200])
    finally:
        if args.keep: print(f"kept: {tmp}")
        else: shutil.rmtree(tmp, ignore_errors=True)
    if failures:
        print(f"clean-install: FAIL ({len(failures)})"); return 1
    print("clean-install: PASS"); return 0

if __name__ == "__main__":
    sys.exit(main())
