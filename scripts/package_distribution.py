#!/usr/bin/env python3
"""Stage and archive one installable pi-port distribution artifact.

Usage:
  python3 scripts/package_distribution.py \
    --binary target/release/pi-port --target aarch64-apple-darwin \
    --pinned-coding-agent /path/to/pi-v1.0.0/packages/coding-agent \
    --pinned-root /path/to/pi-v1.0.0 --out-dir dist

The staged layout is the one `src/package_docs.rs` discovers:
  <name>/bin/pi-port[.exe]  <name>/README.md  <name>/docs/  <name>/examples/
  <name>/LICENSE  <name>/LICENSE.pi  <name>/NOTICE  <name>/README.pi-port.md
Archives are reproducible: sorted entries, pinned mtime/uid/gid, and the
archive's own SHA-256 is written to <archive>.sha256 plus a JSON manifest.
No network, no build: the caller supplies an already-built release binary.
"""
import argparse, hashlib, json, os, shutil, sys, tarfile, zipfile
from pathlib import Path

PINNED_VERSION = "1.0.0"
# Paths the default system prompt advertises (src/package_docs.rs).
ADVERTISED = ["README.md", "docs/extensions.md", "docs/themes.md",
              "docs/skills.md", "docs/prompt-templates.md", "docs/tui.md",
              "docs/keybindings.md", "docs/sdk.md", "docs/custom-provider.md",
              "docs/models.md", "docs/packages.md",
              "docs/environment-variables.md", "docs/mcp.md",
              "docs/codemode.md", "docs/providers.md", "examples/extensions"]
EPOCH = 946684800  # 2000-01-01, reproducible archive timestamps

def sha256_file(path):
    d = hashlib.sha256()
    with open(path, "rb") as h:
        for chunk in iter(lambda: h.read(1 << 20), b""):
            d.update(chunk)
    return d.hexdigest()

def cargo_version(root):
    for line in (root / "Cargo.toml").read_text(encoding="utf-8").splitlines():
        if line.strip().startswith("version") and "=" in line:
            return line.split("=", 1)[1].strip().strip('"')
    raise SystemExit("Cargo.toml: no package version")

def check_pinned(coding_agent, pinned_root):
    pkg = json.loads((coding_agent / "package.json").read_text(encoding="utf-8"))
    if pkg.get("version") != PINNED_VERSION:
        raise SystemExit(f"pinned coding-agent version {pkg.get('version')} != {PINNED_VERSION}")
    for rel in ("README.md", "CHANGELOG.md", "docs", "examples"):
        if not (coding_agent / rel).exists():
            raise SystemExit(f"pinned payload missing {rel}")
    if pinned_root is not None and not (pinned_root / "LICENSE").is_file():
        raise SystemExit("pinned root LICENSE missing (LICENSE.pi source)")
    return pkg

def notice_text(version, target):
    return (
        f"pi-port {version} ({target})\n"
        "pi-port is an independent Rust project owned by dennisonbertram (MIT, LICENSE).\n"
        "The README.md, CHANGELOG.md, docs/, and examples/ in this archive are from\n"
        "Pi 1.0.0 (MIT, Mario Zechner and the Pi contributors, LICENSE.pi):\n"
        "https://github.com/earendil-works/pi/tree/v1.0.0\n"
        "Embedded extension helpers include Pi code (LICENSE.pi), TypeBox (LICENSE.typebox),\n"
        "and partial-json (LICENSE.partial-json).\n"
        "Project README is shipped as README.pi-port.md so the prompt-advertised\n"
        "README.md resolves to the Pi documentation the model is told to read.\n")

def stage(binary, name, target, coding_agent, pinned_root, root, out_dir):
    stage_dir = out_dir / name
    if stage_dir.exists():
        shutil.rmtree(stage_dir)
    (stage_dir / "bin").mkdir(parents=True)
    exe = "pi-port.exe" if target.endswith("windows-gnu") or "windows" in target else "pi-port"
    dest = stage_dir / "bin" / exe
    shutil.copy2(binary, dest)
    if os.name != "nt":
        dest.chmod(0o755)
    shutil.copytree(coding_agent / "docs", stage_dir / "docs")
    shutil.copytree(coding_agent / "examples", stage_dir / "examples")
    for name in ("README.md", "CHANGELOG.md"):
        shutil.copy2(coding_agent / name, stage_dir / name)
    shutil.copy2(root / "LICENSE", stage_dir / "LICENSE")
    shutil.copy2(root / "vendor/pi-tui/get-east-asian-width.LICENSE", stage_dir / "LICENSE.get-east-asian-width")
    shutil.copy2(root / "vendor/pi-ai/LICENSE.partial-json", stage_dir / "LICENSE.partial-json")
    shutil.copy2(root / "vendor/typebox/LICENSE", stage_dir / "LICENSE.typebox")
    upstream_license = (pinned_root / "LICENSE") if pinned_root else (coding_agent / "../../LICENSE")
    shutil.copy2(upstream_license, stage_dir / "LICENSE.pi")
    shutil.copy2(root / "README.md", stage_dir / "README.pi-port.md")
    if (root / "CHANGELOG.md").is_file():
        shutil.copy2(root / "CHANGELOG.md", stage_dir / "CHANGELOG.pi-port.md")
    (stage_dir / "NOTICE").write_text(notice_text(cargo_version(root), target), encoding="utf-8")
    missing = [p for p in ADVERTISED if not (stage_dir / p).exists()]
    if missing:
        raise SystemExit(f"staged tree missing advertised paths: {missing}")
    return stage_dir

def files_under(stage_dir):
    return sorted((p for p in stage_dir.rglob("*") if p.is_file()),
                  key=lambda p: p.relative_to(stage_dir).as_posix())

def write_archive(stage_dir, name, target, out_dir):
    is_win = "windows" in target
    archive = out_dir / (name + (".zip" if is_win else ".tar.gz"))
    if archive.exists():
        archive.unlink()
    if is_win:
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
            for path in files_under(stage_dir):
                arc = (Path(name) / path.relative_to(stage_dir)).as_posix()
                info = zipfile.ZipInfo(arc, date_time=(2000, 1, 1, 0, 0, 0))
                info.compress_type = zipfile.ZIP_DEFLATED
                info.external_attr = (0o755 if path.name.startswith("pi-port") else 0o644) << 16
                z.writestr(info, path.read_bytes())
    else:
        import gzip
        with open(archive, "wb") as raw, \
                gzip.GzipFile(filename="", mode="wb", compresslevel=9, mtime=0, fileobj=raw) as gz, \
                tarfile.open(fileobj=gz, mode="w") as t:
            for path in files_under(stage_dir):
                arc = (Path(name) / path.relative_to(stage_dir)).as_posix()
                info = tarfile.TarInfo(arc)
                data = path.read_bytes()
                info.size, info.mtime, info.uid, info.gid = len(data), EPOCH, 0, 0
                info.uname = info.gname = ""
                info.mode = 0o755 if path.name.startswith("pi-port") else 0o644
                import io; t.addfile(info, io.BytesIO(data))
    return archive

def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--binary", type=Path, required=True)
    ap.add_argument("--target", required=True,
                    help="e.g. aarch64-apple-darwin, x86_64-unknown-linux-gnu, "
                         "aarch64-unknown-linux-gnu, x86_64-pc-windows-gnu")
    ap.add_argument("--pinned-coding-agent", type=Path, required=True)
    ap.add_argument("--pinned-root", type=Path, default=None,
                    help="upstream repo root holding LICENSE (default: two levels up)")
    ap.add_argument("--out-dir", type=Path, default=Path("dist"))
    ap.add_argument("--source-root", type=Path,
                    default=Path(__file__).resolve().parent.parent)
    ap.add_argument("--source-revision", default=None)
    args = ap.parse_args()
    root, out = args.source_root.resolve(), args.out_dir
    out.mkdir(parents=True, exist_ok=True)
    if not args.binary.is_file():
        raise SystemExit(f"binary not found: {args.binary}")
    check_pinned(args.pinned_coding_agent, args.pinned_root)
    version = cargo_version(root)
    name = f"pi-port-{version}-{args.target}"
    stage_dir = stage(args.binary, name, args.target, args.pinned_coding_agent,
                      args.pinned_root, root, out)
    archive = write_archive(stage_dir, name, args.target, out)
    digest = sha256_file(archive)
    (out / (archive.name + ".sha256")).write_text(f"{digest}  {archive.name}\n", encoding="utf-8")
    manifest = {"name": name, "version": version, "target": args.target,
                "binary": "bin/pi-port.exe" if "windows" in args.target else "bin/pi-port",
                "archive": archive.name, "sha256": digest,
                "size_bytes": archive.stat().st_size,
                "source_revision": args.source_revision,
                "pinned_upstream": {"version": PINNED_VERSION,
                                    "path": "packages/coding-agent@a13d35a742c6ef8462812a28fbe1d8c8b7431c32"},
                "files": [{"path": p.relative_to(stage_dir).as_posix(),
                           "sha256": sha256_file(p), "size_bytes": p.stat().st_size}
                          for p in files_under(stage_dir)]}
    (out / (name + ".manifest.json")).write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"staged: {stage_dir} ({len(manifest['files'])} files)")
    print(f"archive: {archive} sha256={digest} size={manifest['size_bytes']}")

if __name__ == "__main__":
    main()
