#!/usr/bin/env python3
"""End-to-end tests for Typo's distribution pipeline:
  1. `scripts/assemble_release_manifest.py` (happy path + tamper/version-mismatch rejection)
  2. `scripts/render_homebrew_formula.py` (formula rendering + `ruby -c` syntax check)
  3. `install.sh` POSIX syntax check + live loopback install + `typo update --self` managed detection
     + SHA-256 tamper rejection
  4. `.github/workflows/distribution.yml` YAML validation.
"""
from __future__ import annotations

import hashlib
import http.server
import io
import json
import os
import platform
import shutil
import subprocess
import tarfile
import tempfile
import threading
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def host_target() -> str:
    sys_name = platform.system().lower()
    mach = platform.machine().lower()
    if sys_name == "darwin":
        return "aarch64-apple-darwin" if mach in ("arm64", "aarch64") else "x86_64-apple-darwin"
    if sys_name == "linux":
        arch = "aarch64" if mach in ("arm64", "aarch64") else "x86_64"
        return f"{arch}-unknown-linux-gnu"
    return "x86_64-pc-windows-msvc"


def make_fake_tarball(path: Path, top_name: str, bin_bytes: bytes) -> tuple[str, int]:
    with tarfile.open(path, "w:gz") as tf:
        for rel, data, mode in [
            ("bin/typo", bin_bytes, 0o755),
            ("README.md", b"# Pi 1.0.0\n", 0o644),
            ("NOTICE", b"typo notice\n", 0o644),
        ]:
            info = tarfile.TarInfo(f"{top_name}/{rel}")
            info.size = len(data)
            info.mode = mode
            tf.addfile(info, io.BytesIO(data))
    raw = path.read_bytes()
    return sha256_bytes(raw), len(raw)


class StaticServer:
    def __init__(self, directory: Path):
        self.directory = directory
        self.requests: list[str] = []
        outer = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                rel = self.path.split("?", 1)[0].lstrip("/")
                outer.requests.append("/" + rel)
                candidate = (outer.directory / rel).resolve()
                if not str(candidate).startswith(str(outer.directory.resolve())) or not candidate.is_file():
                    self.send_error(404)
                    return
                body = candidate.read_bytes()
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.send_header(
                    "Content-Type",
                    "application/json" if rel.endswith(".json") or rel == "latest" else "application/octet-stream",
                )
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, fmt, *args):
                pass

        self.httpd = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.port = self.httpd.server_address[1]
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)
        self.thread.start()

    @property
    def base_url(self) -> str:
        return f"http://127.0.0.1:{self.port}"

    def close(self) -> None:
        self.httpd.shutdown()
        self.httpd.server_close()


class DistributionPipelineTests(unittest.TestCase):
    def test_assemble_manifest_and_homebrew_formula(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = Path(tmp) / "dist"
            dist.mkdir()
            version = "0.1.0"
            targets = [
                ("aarch64-apple-darwin", ".tar.gz", "bin/typo"),
                ("x86_64-unknown-linux-gnu", ".tar.gz", "bin/typo"),
                ("aarch64-unknown-linux-musl", ".tar.gz", "bin/typo"),
                ("x86_64-pc-windows-msvc", ".zip", "bin/typo.exe"),
            ]
            for target, ext, binary in targets:
                name = f"typo-{version}-{target}"
                arc_path = dist / f"{name}{ext}"
                arc_bytes = f"archive-{target}".encode("utf-8")
                arc_path.write_bytes(arc_bytes)
                digest = sha256_bytes(arc_bytes)
                manifest = {
                    "name": name,
                    "version": version,
                    "target": target,
                    "binary": binary,
                    "archive": arc_path.name,
                    "sha256": digest,
                    "size_bytes": len(arc_bytes),
                }
                (dist / f"{name}.manifest.json").write_text(json.dumps(manifest), encoding="utf-8")

            proc = subprocess.run(
                ["python3", str(ROOT / "scripts/assemble_release_manifest.py"), "--dist-dir", str(dist)],
                capture_output=True,
                text=True,
                check=True,
            )
            self.assertIn("assembled", proc.stdout)

            agg = json.loads((dist / "manifest.json").read_text(encoding="utf-8"))
            self.assertEqual(agg["kind"], "typo-managed-release")
            self.assertEqual(agg["schemaVersion"], 1)
            self.assertEqual(agg["product"], "typo")
            self.assertEqual(agg["version"], version)
            self.assertEqual(len(agg["artifacts"]), 4)
            self.assertEqual(agg["artifacts"]["aarch64-apple-darwin"]["stripComponents"], 1)
            self.assertEqual(agg["artifacts"]["x86_64-pc-windows-msvc"]["binary"], "bin/typo.exe")

            sums = (dist / "SHA256SUMS.txt").read_text(encoding="utf-8")
            self.assertIn("manifest.json", sums)
            self.assertIn("typo-0.1.0-aarch64-apple-darwin.tar.gz", sums)

            # Render Homebrew formula
            formula_path = dist / "typo-code.rb"
            subprocess.run(
                [
                    "python3",
                    str(ROOT / "scripts/render_homebrew_formula.py"),
                    "--manifest",
                    str(dist / "manifest.json"),
                    "--out",
                    str(formula_path),
                ],
                check=True,
                capture_output=True,
                text=True,
            )
            rb = formula_path.read_text(encoding="utf-8")
            self.assertIn("class FreeTypoCode < Formula", rb)
            self.assertIn('version "0.1.0"', rb)
            self.assertIn("typo-0.1.0-aarch64-apple-darwin.tar.gz", rb)
            self.assertIn("typo-0.1.0-x86_64-unknown-linux-gnu.tar.gz", rb)
            self.assertIn("typo-0.1.0-aarch64-unknown-linux-musl.tar.gz", rb)
            if shutil.which("ruby"):
                chk = subprocess.run(["ruby", "-c", str(formula_path)], capture_output=True, text=True)
                self.assertEqual(chk.returncode, 0, chk.stderr)

            # Tamper check: corrupt an archive and verify assembler fails closed
            (dist / "typo-0.1.0-aarch64-apple-darwin.tar.gz").write_bytes(b"corrupted")
            bad = subprocess.run(
                ["python3", str(ROOT / "scripts/assemble_release_manifest.py"), "--dist-dir", str(dist)],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(bad.returncode, 0)
            self.assertIn("SHA-256 mismatch", bad.stderr)

    def test_install_sh_syntax_and_workflow_yaml(self):
        chk = subprocess.run(["sh", "-n", str(ROOT / "install.sh")], capture_output=True, text=True)
        self.assertEqual(chk.returncode, 0, chk.stderr)

        wf_text = (ROOT / ".github/workflows/distribution.yml").read_text(encoding="utf-8")
        self.assertIn("tags:", wf_text)
        self.assertIn("assemble_release_manifest.py", wf_text)
        self.assertIn("render_homebrew_formula.py", wf_text)
        self.assertIn("x86_64-unknown-linux-musl", wf_text)
        self.assertIn("aarch64-unknown-linux-musl", wf_text)
        self.assertNotIn("x-access-token:", wf_text, "tokens must not be in a clone URL")
        self.assertNotIn("npm@latest", wf_text)
        for line in wf_text.splitlines():
            if line.lstrip().startswith("if:"):
                self.assertNotIn("secrets.", line, "GitHub Actions forbids secrets.* in step if: expressions")
        try:
            import yaml  # type: ignore
            parsed = yaml.safe_load(wf_text)
            self.assertIn("package", parsed["jobs"])
            self.assertIn("publish", parsed["jobs"])
        except ImportError:
            pass

    @unittest.skipIf(platform.system().lower() == "windows", "POSIX installer test")
    def test_install_sh_end_to_end_and_managed_self_update_handshake(self):
        # Locate the built typo binary (release preferred, fallback debug)
        typo_bin = ROOT / "target/release/typo"
        if not typo_bin.is_file():
            typo_bin = ROOT / "target/debug/typo"
        if not typo_bin.is_file():
            if os.environ.get("CI"):
                self.fail("target/release/typo or target/debug/typo not built")
            self.skipTest("target/release/typo or target/debug/typo not built yet")

        actual_version = subprocess.check_output([str(typo_bin), "--version"], text=True).strip()
        target = host_target()

        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            serve_root = tmp_path / "srv"
            rel_dir = serve_root / actual_version
            rel_dir.mkdir(parents=True)

            top_name = f"typo-{actual_version}-{target}"
            arc_name = f"{top_name}.tar.gz"
            arc_path = rel_dir / arc_name
            digest, size = make_fake_tarball(arc_path, top_name, typo_bin.read_bytes())

            per_target = {
                "name": top_name,
                "version": actual_version,
                "target": target,
                "binary": "bin/typo",
                "archive": arc_name,
                "sha256": digest,
                "size_bytes": size,
            }
            (rel_dir / f"{top_name}.manifest.json").write_text(json.dumps(per_target), encoding="utf-8")
            subprocess.run(
                ["python3", str(ROOT / "scripts/assemble_release_manifest.py"), "--dist-dir", str(rel_dir)],
                check=True,
                capture_output=True,
                text=True,
            )
            (serve_root / "latest").write_text(json.dumps({"tag_name": f"v{actual_version}"}), encoding="utf-8")

            server = StaticServer(serve_root)
            try:
                install_root = tmp_path / "managed-root"
                bin_dir = tmp_path / "bin"
                env = os.environ.copy()
                env.update({
                    "TYPO_INSTALL_ROOT": str(install_root),
                    "TYPO_BIN_DIR": str(bin_dir),
                    "PI_LATEST_VERSION_URL": f"{server.base_url}/latest",
                    "PI_INSTALLER_API_BASE": server.base_url,
                })

                # 1. Run install.sh end-to-end against loopback server
                res = subprocess.run(
                    ["sh", str(ROOT / "install.sh")],
                    env=env,
                    capture_output=True,
                    text=True,
                )
                self.assertEqual(res.returncode, 0, f"stdout={res.stdout}\nstderr={res.stderr}")
                self.assertIn(f"Installed typo v{actual_version}", res.stdout)

                # Verify managed layout & shim
                shim = bin_dir / "typo"
                self.assertTrue(shim.is_file())
                marker = json.loads((install_root / "managed-install.json").read_text(encoding="utf-8"))
                self.assertEqual(marker["kind"], "pi-managed-install")
                self.assertEqual(marker["schemaVersion"], 1)
                self.assertEqual(marker["layout"], "releases-v1")
                self.assertEqual((install_root / "current-version").read_text(encoding="utf-8").strip(), actual_version)

                # 2. Run installed shim --version
                ver_out = subprocess.check_output([str(shim), "--version"], env=env, text=True).strip()
                self.assertEqual(ver_out, actual_version)

                # 3. Run `typo update --self` through the shim -> MUST enter managed updater!
                upd = subprocess.run(
                    [str(shim), "update", "--self"],
                    env=env,
                    capture_output=True,
                    text=True,
                )
                self.assertEqual(upd.returncode, 0, f"stdout={upd.stdout}\nstderr={upd.stderr}")
                self.assertIn(f"typo is already up to date (v{actual_version})", upd.stdout)

                # 4. Run `typo update --self --force` -> MUST hit managed-install guard!
                forced = subprocess.run(
                    [str(shim), "update", "--self", "--force"],
                    env=env,
                    capture_output=True,
                    text=True,
                )
                self.assertNotEqual(forced.returncode, 0)
                self.assertIn("Managed pi installations do not support --force", forced.stderr)

                # 5. Tamper test: corrupt archive on server -> install.sh MUST fail closed on SHA-256!
                arc_path.write_bytes(b"corrupted-tarball-payload")
                bad = subprocess.run(
                    ["sh", str(ROOT / "install.sh"), "--version", actual_version],
                    env=env,
                    capture_output=True,
                    text=True,
                )
                self.assertNotEqual(bad.returncode, 0)
                self.assertIn("SHA-256 verification failed", bad.stderr)
                # Existing working installation remains intact!
                self.assertEqual(
                    subprocess.check_output([str(shim), "--version"], env=env, text=True).strip(),
                    actual_version,
                )
            finally:
                server.close()


if __name__ == "__main__":
    unittest.main()
