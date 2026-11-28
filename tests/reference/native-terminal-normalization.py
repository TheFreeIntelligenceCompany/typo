#!/usr/bin/env python3
"""PTY differential for terminal-boundary normalization (Pi 1.0.0 vs pi-port).

Usage: python3 tests/reference/native-terminal-normalization.py PI RUST

The pinned TUI expands visible tabs to three cells in Text/widget/overlay
components, while the editor stores pasted tabs as four spaces. It also
decomposes Thai/Lao AM for terminal output and leaves complete OSC/APC
payloads untouched in the overlay path. This script observes those rules in
both TUI modes without a provider: bracketed paste exercises the editor,
setWidget/setHeader exercise extension component lines, and an overlay keeps
raw component lines on screen. Evidence class: TRUE-PTY.
"""
import json
import os
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_cells import Pty, base_env  # noqa: E402

THAI = "ຳ"                 # U+0EB3 LAO AM
THAI_DECOMPOSED = "ໍາ"    # U+0ECD + U+0EB2
OSC = "\x1b]8;;https://example.test/a\tb\x07"
OSC_END = "\x1b]8;;\x07"

EMPTY_EXT = r"""
export default pi => {};
"""

WIDGET_EXT = r"""
export default pi => {
  pi.on("session_start", (_event, ctx) => {
    ctx.ui.setWidget("normalization-probe", [
      "WGT\tA ຳ",
      "\x1b]8;;https://example.test/a\tb\x07LINK\tX\x1b]8;;\x07",
      "\x1b_payload\tdata\x1b\\APC\tY",
    ], {placement: "aboveEditor"});
  });
};
"""

EXTRAS_EXT = r"""
export default pi => {
  pi.on("session_start", (_event, ctx) => {
    ctx.ui.setFooter(() => ({
      render() { return ["FTR\tA ຳ", "\x1b]8;;https://example.test/a\tb\x07FLINK\tX\x1b]8;;\x07"]; },
      invalidate() {},
    }));
  });
  pi.registerCommand("normalization-header", {
    handler: async (_args, ctx) => {
      ctx.ui.setHeader(() => ({
        render() { return ["HDR\tA ຳ", "\x1b]8;;https://example.test/a\tb\x07HLINK\tX\x1b]8;;\x07"]; },
        invalidate() {},
        dispose() {},
      }));
      await new Promise(resolve => setTimeout(resolve, 8000));
    },
  });
};
"""

OVERLAY_EXT = r"""
export default pi => {
  pi.registerCommand("normalization-overlay", {
    handler: async (_args, ctx) => {
      ctx.ui.custom(() => ({
        render() { return [
          "OVL\tA ຳ",
          "\x1b]8;;https://example.test/a\tb\x07OLINK\tX\x1b]8;;\x07",
          "\x1b_payload\tdata\x07OAPC\tY",
        ]; },
        invalidate() {},
        dispose() {},
      }), {overlay: true, overlayOptions: {width: 60, anchor: "center"}});
      await new Promise(resolve => setTimeout(resolve, 8000));
    },
  });
};
"""


def configure(root, extension):
    root.mkdir(parents=True, exist_ok=True)
    (root / "ext.mjs").write_text(extension)
    (root / "models.json").write_text(json.dumps({"providers": {"fake": {
        "api": "openai-completions", "apiKey": "x",
        "baseUrl": "http://127.0.0.1:1/v1", "models": [{"id": "a"}]}}}))
    return root


def launch(exe, root, mode):
    return Pty(
        exe,
        ["--offline", "--tui-mode", mode, "--use-theme", "dark",
         "--model", "fake/a", "--no-session", "-e", str(root / "ext.mjs")],
        base_env(root), root, 100, 30,
    )


def rows_with(proc, marker):
    return [row["text"] for row in proc.screen.snapshot()
            if marker in row["text"]]


def run_prompt(exe, mode, temp):
    root = configure(Path(temp) / f"prompt-{Path(exe).name}-{mode}", EMPTY_EXT)
    proc = launch(exe, root, mode)
    try:
        assert proc.settle(0.4, 25), f"{exe} ({mode}) did not start"
        # The ordinary terminal paste path stores tabs as four spaces.
        proc.send(f"\x1b[200~DRAFT\tB {THAI}\x1b[201~".encode())
        rows = rows_with(proc, "DRAFT")
        return {"rows": rows, "raw": bytes(proc.raw)}
    finally:
        proc.close()


def run_widget(exe, mode, temp):
    root = configure(Path(temp) / f"widget-{Path(exe).name}-{mode}", WIDGET_EXT)
    proc = launch(exe, root, mode)
    try:
        assert proc.settle(0.5, 25), f"{exe} ({mode}) did not start"
        return {
            "widget": rows_with(proc, " WGT"),
            "link": rows_with(proc, " LINK"),
            "apc": rows_with(proc, " APC"),
            "raw": bytes(proc.raw),
        }
    finally:
        proc.close()


def run_extras(exe, mode, temp):
    root = configure(Path(temp) / f"extras-{Path(exe).name}-{mode}", EXTRAS_EXT)
    proc = launch(exe, root, mode)
    try:
        assert proc.settle(0.5, 25), f"{exe} ({mode}) did not start"
        proc.send(b"/normalization-header\r")
        proc.settle(0.5, 20)
        return {
            "footer": rows_with(proc, "FTR"),
            "footer_link": rows_with(proc, "FLINK"),
            "header": rows_with(proc, "HDR"),
            "header_link": rows_with(proc, "HLINK"),
            "raw": bytes(proc.raw),
        }
    finally:
        proc.close()


def run_overlay(exe, mode, temp):
    root = configure(Path(temp) / f"overlay-{Path(exe).name}-{mode}", OVERLAY_EXT)
    proc = launch(exe, root, mode)
    try:
        assert proc.settle(0.5, 25), f"{exe} ({mode}) did not start"
        proc.send(b"/normalization-overlay\r")
        proc.settle(0.5, 20)
        return {
            "prompt": rows_with(proc, "OVL"),
            "link": rows_with(proc, "OLINK"),
            "apc": rows_with(proc, "OAPC"),
            "raw": bytes(proc.raw),
        }
    finally:
        proc.close()


def require(problems, condition, message):
    if not condition:
        problems.append(message)


def marker_row(rows, marker):
    return next((row for row in rows if marker in row), None)


def check_prompt(observed):
    problems = []
    row = marker_row(observed["rows"], "DRAFT")
    require(problems, row is not None and f"DRAFT    B {THAI_DECOMPOSED}" in row,
            f"prompt rows {observed['rows']!r}")
    require(problems, b"\t" not in observed["raw"],
            "prompt output contains a literal tab")
    return problems


def check_widget(observed):
    problems = []
    row = marker_row(observed["widget"], "WGT")
    require(problems, row is not None and f"WGT   A {THAI_DECOMPOSED}" in row,
            f"widget row {observed['widget']!r}")
    require(problems, marker_row(observed["link"], "LINK") is not None,
            f"OSC widget row {observed['link']!r}")
    require(problems, marker_row(observed["apc"], "APC") is not None,
            f"APC widget row {observed['apc']!r}")
    raw = observed["raw"]
    require(problems, b"\x1b]8;;https://example.test/a   b\x07LINK   X" in raw,
            "widget OSC payload was not expanded like Pi's Text component")
    require(problems, b"\x1b_payload   data\x1b\\APC   Y" in raw,
            "widget APC payload was not expanded like Pi's Text component")
    require(problems, b"\t" not in raw, "widget output contains a literal tab")
    return problems


def check_extras(observed):
    problems = []
    for key, marker, expected in (
        ("footer", "FTR", f"FTR   A {THAI_DECOMPOSED}"),
        ("footer_link", "FLINK", "FLINK   X"),
        ("header", "HDR", f"HDR   A {THAI_DECOMPOSED}"),
        ("header_link", "HLINK", "HLINK   X"),
    ):
        row = marker_row(observed[key], marker)
        require(problems, row is not None and expected in row,
                f"{key} row {observed[key]!r}")
    raw = observed["raw"]
    require(problems, b"\x1b]8;;https://example.test/a\tb\x07FLINK   X" in raw,
            "footer OSC payload tab was not preserved")
    require(problems, b"\x1b]8;;https://example.test/a\tb\x07HLINK   X" in raw,
            "header OSC payload tab was not preserved")
    return problems


def check_overlay(observed):
    problems = []
    row = marker_row(observed["prompt"], "OVL")
    require(problems, row is not None and f"OVL   A {THAI_DECOMPOSED}" in row,
            f"overlay row {observed['prompt']!r}")
    require(problems, marker_row(observed["link"], "OLINK") is not None,
            f"overlay OSC row {observed['link']!r}")
    raw = observed["raw"]
    require(problems, b"\x1b]8;;https://example.test/a\tb\x07OLINK   X" in raw,
            "overlay OSC payload tab was not preserved")
    require(problems, b"\x1b_payload\tdata\x07OAPC   Y" in raw,
            "overlay APC payload tab was not preserved")
    require(problems, raw.count(b"\t") == 2,
            f"overlay raw tab count {raw.count(b'\t')} != 2")
    return problems


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    pi, rust = map(os.path.abspath, sys.argv[1:])
    failures = []
    with tempfile.TemporaryDirectory(prefix="native-normalization-") as temp:
        for mode in ("regular", "fullscreen"):
            for scenario, run, check in (
                ("prompt", run_prompt, check_prompt),
                ("widget", run_widget, check_widget),
                ("header/footer", run_extras, check_extras),
                ("overlay", run_overlay, check_overlay),
            ):
                outcomes = {}
                for label, exe in (("pi", pi), ("rust", rust)):
                    try:
                        outcomes[label] = run(exe, mode, temp)
                    except Exception as error:
                        failures.append(f"[{mode}/{scenario}/{label}] run failed: {error}")
                        outcomes[label] = None
                for label, observed in outcomes.items():
                    if observed is None:
                        continue
                    for problem in check(observed):
                        failures.append(f"[{mode}/{scenario}/{label}] {problem}")
                print(f"[{mode}] {scenario}: " + ("OK" if not any(
                    f"[{mode}/{scenario}/" in failure for failure in failures) else "MISMATCH"))
    if failures:
        print("\n".join(failures), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
