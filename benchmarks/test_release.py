#!/usr/bin/env python3
"""Unit tests for release.py pure helpers (no build, no network, no sockets).

Run: python3 -m unittest benchmarks.test_release -v
"""
import hashlib
from pathlib import Path
import struct
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import release as bench


class SummarizeTest(unittest.TestCase):
    def test_spread(self):
        stats = bench.summarize([10.0, 20.0, 30.0, 40.0, 100.0])
        self.assertEqual(stats["n"], 5)
        self.assertEqual(stats["median"], 30.0)
        self.assertEqual(stats["mean"], 40.0)
        self.assertEqual(stats["min"], 10.0)
        self.assertEqual(stats["max"], 100.0)
        self.assertEqual(stats["p95"], 100.0)
        self.assertGreater(stats["stdev"], 0.0)
        self.assertEqual(stats["raw"], [10.0, 20.0, 30.0, 40.0, 100.0])

    def test_single_sample(self):
        stats = bench.summarize([7.5])
        self.assertEqual(stats["median"], 7.5)
        self.assertEqual(stats["stdev"], 0.0)
        self.assertEqual(stats["p95"], 7.5)


class AssessTest(unittest.TestCase):
    def test_faster_candidate_passes(self):
        verdict = bench.assess(200.0, 10.0)
        self.assertEqual(verdict["regressions"], [])
        self.assertEqual(verdict["ratio_ref_over_candidate"], 20.0)

    def test_slower_candidate_flagged(self):
        verdict = bench.assess(10.0, 20.0)
        self.assertEqual(len(verdict["regressions"]), 1)

    def test_baseline_threshold(self):
        # Reference stays faster throughout so only the baseline rule can flag.
        self.assertEqual(bench.assess(200.0, 105.0, baseline_median=100.0)["regressions"], [])
        self.assertEqual(len(bench.assess(200.0, 120.0, baseline_median=100.0)["regressions"]), 1)


class ArtifactTest(unittest.TestCase):
    def test_sha256_and_format(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "bin"
            path.write_bytes(b"\xcf\xfa\xed\xfe" + struct.pack("<I", 0x0100000C) + b"\0" * 24)
            self.assertEqual(bench.detect_format(path), ("Mach-O", "arm64"))
            data = Path(tmp) / "data"
            data.write_bytes(b"abc")
            self.assertEqual(bench.sha256_file(data), hashlib.sha256(b"abc").hexdigest())


if __name__ == "__main__":
    unittest.main()
