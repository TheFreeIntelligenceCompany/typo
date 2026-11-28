#!/usr/bin/env python3
"""Unit tests for package_distribution helpers (no build, no network).
Run: python3 -m unittest scripts.test_package_distribution -v"""
import json, sys, tarfile, tempfile, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
import package_distribution as pkg

class PackageTest(unittest.TestCase):
    def fixture(self, tmp):
        root = Path(tmp)
        (root / "Cargo.toml").write_text('[package]\nname="pi-port"\nversion="0.1.0"\n')
        (root / "LICENSE").write_text("MIT License\nCopyright (c) 2026 dennisonbertram\n")
        for library, filename in [("pi-ai", "LICENSE.partial-json"), ("typebox", "LICENSE")]:
            directory = root / "vendor" / library
            directory.mkdir(parents=True)
            (directory / filename).write_text(f"{library} license")
        (root / "vendor/pi-tui").mkdir(parents=True)
        (root / "vendor/pi-tui/get-east-asian-width.LICENSE").write_text("width table license")
        (root / "README.md").write_text("# pi-port\n")
        (root / "CHANGELOG.md").write_text("# pi-port releases\n")
        ca = root / "pin/packages/coding-agent"; ca.mkdir(parents=True)
        (ca / "package.json").write_text(json.dumps({"version": "1.0.0"}))
        (ca / "README.md").write_text("# Pi\n")
        (ca / "CHANGELOG.md").write_text("# Pi releases\n")
        for rel in pkg.ADVERTISED:
            p = ca / rel
            if p.suffix: p.parent.mkdir(parents=True, exist_ok=True); p.write_text("x\n")
            else: p.mkdir(parents=True, exist_ok=True)
        (root / "pin/LICENSE").write_text("MIT License\nCopyright (c) Mario Zechner\n")
        binary = root / "pi-port"; binary.write_bytes(b"\x7fELF fake")
        return root, ca, binary

    def test_stage_and_reproducible_archive(self):
        with tempfile.TemporaryDirectory() as tmp:
            root, ca, binary = self.fixture(tmp)
            out = root / "dist"
            staged = pkg.stage(binary, "pi-port-0.1.0-x86_64-unknown-linux-gnu",
                               "x86_64-unknown-linux-gnu", ca, root / "pin", root, out)
            self.assertTrue((staged / "bin/pi-port").is_file())
            self.assertEqual((staged / "CHANGELOG.md").read_bytes(), (ca / "CHANGELOG.md").read_bytes())
            self.assertEqual((staged / "CHANGELOG.pi-port.md").read_bytes(), (root / "CHANGELOG.md").read_bytes())
            self.assertEqual((staged / "LICENSE.get-east-asian-width").read_text(), "width table license")
            self.assertEqual((staged / "LICENSE.partial-json").read_text(), "pi-ai license")
            self.assertEqual((staged / "LICENSE.typebox").read_text(), "typebox license")
            self.assertTrue((staged / "NOTICE").read_text().count("dennisonbertram"))
            a1 = pkg.write_archive(staged, staged.name, "x86_64-unknown-linux-gnu", out)
            h1 = pkg.sha256_file(a1); a1.rename(root / "a1.tgz")
            a2 = pkg.write_archive(staged, staged.name, "x86_64-unknown-linux-gnu", out)
            self.assertEqual(h1, pkg.sha256_file(a2))  # reproducible bytes
            with tarfile.open(a2) as t:
                names = t.getnames()
            self.assertIn("pi-port-0.1.0-x86_64-unknown-linux-gnu/docs/models.md", names)

    def test_pinned_version_gate(self):
        with tempfile.TemporaryDirectory() as tmp:
            root, ca, _ = self.fixture(tmp)
            (ca / "package.json").write_text(json.dumps({"version": "9.9.9"}))
            with self.assertRaises(SystemExit):
                pkg.check_pinned(ca, root / "pin")

if __name__ == "__main__":
    unittest.main()
