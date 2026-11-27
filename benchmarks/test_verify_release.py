#!/usr/bin/env python3
"""Unit tests for verify_release pure helpers (no build, no network).

Run: python3 -m unittest benchmarks.test_verify_release -v
     (or: python3 benchmarks/test_verify_release.py)
"""
import hashlib
from pathlib import Path
import struct
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import verify_release as gate


def write(path, data):
    path.write_bytes(data)
    return path


class DetectFormatTest(unittest.TestCase):
    def test_mach_o_arm64(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = write(Path(tmp) / "bin", b"\xcf\xfa\xed\xfe" + struct.pack("<I", 0x0100000C) + b"\0" * 24)
            self.assertEqual(gate.detect_format(path), ("Mach-O", "arm64"))

    def test_elf_x86_64_and_pe(self):
        with tempfile.TemporaryDirectory() as tmp:
            elf = bytearray(64)
            elf[:4] = b"\x7fELF"
            struct.pack_into("<H", elf, 18, 0x3E)
            self.assertEqual(gate.detect_format(write(Path(tmp) / "elf", bytes(elf))), ("ELF", "x86_64"))
            pe = bytearray(256)
            pe[:2] = b"MZ"
            struct.pack_into("<I", pe, 0x3C, 128)
            pe[128:132] = b"PE\x00\x00"
            struct.pack_into("<H", pe, 132, 0x8664)
            self.assertEqual(gate.detect_format(write(Path(tmp) / "pe", bytes(pe))), ("PE", "x86_64"))

    def test_unknown_and_sha256(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = write(Path(tmp) / "bin", b"not a binary")
            self.assertEqual(gate.detect_format(path)[0], "unknown")
            self.assertEqual(gate.sha256_file(path), hashlib.sha256(b"not a binary").hexdigest())


class CargoMetadataTest(unittest.TestCase):
    def test_real_cargo_toml(self):
        root = Path(__file__).resolve().parent.parent
        metadata = gate.cargo_metadata(root)
        self.assertEqual(metadata["name"], "pi-port")
        self.assertEqual(metadata["license"], "MIT")
        self.assertTrue(metadata["version"])


if __name__ == "__main__":
    unittest.main()
