#!/usr/bin/env python3
"""Differential PTY adapter for packages/tui/test/overlay-options.test.ts.

Usage: python3 tests/reference/overlay-options-parity.py \
    /path/to/pinned/packages/tui/test/overlay-options.test.ts \
    /path/to/pi /path/to/pi-port [--json PATH]

The pinned suite drives TuiMainScreen in process: it shows StaticOverlay
components with OverlayOptions (width, minWidth, maxHeight, anchor, row, col,
margin, offsetX/offsetY), renders them over empty or styled base content on a
VirtualTerminal, and asserts on the composited viewport, the width each
component was asked to render at, and cursor visibility.

Extensions reach the same production geometry through the public
``ctx.ui.custom`` API with ``overlay: true`` and ``overlayOptions``; the
overlay host resolves widths, margins, anchors, offsets, percentages and
maxHeight in src/extensions/custom-ui.mjs::show and paints the composited
frames in src/extensions/custom_ui.rs::Views. Every scenario below replays the
suite's overlay configuration through that API inside a real PTY, once with the
official Pi 1.0.0 binary and once with the Rust port, and compares what an
extension can observe:

  * the width passed to each overlay component's render(width) (the suite's
    requestedWidth),
  * the handle's getBounds() row/col/width/height (the suite's overlay
    placement),
  * the visible VT screen rows after the render (the suite's
    terminal.getViewport()).

The oracle is the unmodified pinned suite, run with ``node --test`` before any
comparison: its literal titles, order, pass/fail/skip counts and duration are
recorded and any unexpected result aborts the run. The Pi observations must
satisfy the translated assertions first, so a translation mistake aborts the
run instead of being reported as a Rust divergence.

Evidence class: TRUE-PTY. Requires pty.openpty(); no provider, network or
credentials are used (``--offline``; the model warning in the base UI is
irrelevant because every assertion is scoped to overlay text and bounds).
"""
import json
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_cells import Pty, base_env  # noqa: E402

PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = "packages/tui/test/overlay-options.test.ts"

FIXTURE = r"""
const fs = require("node:fs");
const path = require("node:path");

module.exports = (pi) => {
  const dir = process.cwd();
  const handles = new Map();
  const widths = new Map();
  let context;

  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const mark = (name) => fs.writeFileSync(path.join(dir, name), "1");
  const exists = (name) => fs.existsSync(path.join(dir, name));
  const waitFor = async (name, timeout = 30000) => {
    const deadline = Date.now() + timeout;
    while (!exists(name)) {
      if (Date.now() > deadline) throw new Error("timeout waiting for " + name);
      await sleep(20);
    }
  };

  const overlaySnapshot = () => {
    const overlays = {};
    for (const name of widths.keys()) {
      overlays[name] = {
        widths: [...widths.get(name)],
        bounds: handles.get(name)?.getBounds(),
      };
    }
    return { overlays };
  };

  const show = async (spec) => {
    const name = spec.name;
    if (!widths.has(name)) widths.set(name, []);
    const options = {
      overlay: true,
      overlayOptions: { ...(spec.options || {}) },
      onHandle(handle) { handles.set(name, handle); },
    };
    const lines = spec.lines;
    const factory = () => ({
      render(width) { widths.get(name).push(width); return lines; },
      invalidate() {},
      dispose() {},
    });
    context.ui.custom(factory, options);
    const deadline = Date.now() + 5000;
    while (!handles.has(name)) {
      if (Date.now() > deadline) throw new Error("no handle for " + name);
      await sleep(20);
    }
    await sleep(60);
  };

  const apply = async (op) => {
    if (op.show) return show(op.show);
    if (op.hide) return handles.get(op.hide).hide();
    throw new Error("unknown op " + JSON.stringify(op));
  };

  pi.on("session_start", (_event, ctx) => {
    const {base} = JSON.parse(fs.readFileSync(path.join(dir, "script.json"), "utf8"));
    if (!base) return;
    ctx.ui.setHeader(() => ({
      render(width) {
        const line = base === "styled"
          ? "\x1b[1m\x1b[38;2;255;0;0m" + "X".repeat(width) + "\x1b[0m"
          : "See \x1b]8;;file:///path/to/file.ts\x07file.ts\x1b]8;;\x07 for details " + "X".repeat(Math.max(0, width - 30));
        return [line, line, line];
      },
      invalidate() {},
    }));
  });

  pi.registerCommand("ovl", {
    handler: async (_args, ctx) => {
      context = ctx;
      const script = JSON.parse(fs.readFileSync(path.join(dir, "script.json"), "utf8"));
      for (const [index, block] of script.blocks.entries()) {
        for (const op of block.ops || []) await apply(op);
        await sleep(200);
        mark("ready-" + (index + 1));
        await waitFor("next-" + (index + 1));
        await sleep(150);
        const phasePath = path.join(dir, "phase-" + (index + 1) + ".json");
        fs.writeFileSync(phasePath + ".tmp", JSON.stringify(overlaySnapshot()));
        fs.renameSync(phasePath + ".tmp", phasePath);
      }
      mark("done");
      // Hold the command open briefly so the last observation is not disturbed
      // by the base editor taking the terminal back.
      await sleep(300);
    },
  });
};
"""


def show(name, lines, **options):
    return {"show": {"name": name, "lines": lines, "options": options}}


def hide(name):
    return {"hide": name}


W = "X" * 100
COMPLEX = (
    "\x1b[48;2;40;50;40m \x1b[38;2;128;128;128mSome styled content\x1b[39m\x1b[49m"
    + "\x1b]8;;http://example.com\x07link\x1b]8;;\x07"
    + " more content " * 10
)

# scenario -> [phase]; each phase is {"ops": [...], "expect": {...}}.
# Expectations mirror the suite's assertions where it makes one and the
# documented intent of the remaining "must not crash" cases:
#   width_last: last render(width) per overlay (the suite's requestedWidth)
#   bounds:     handle.getBounds() subset per overlay
#   rows:       assertions on one 0-based viewport row
#   any_row:    text must appear on a row in [lo, hi] (rowPercent check)
#   screen:     text must not appear anywhere on screen
SCENARIOS = {
    "overflow": [
        {"ops": [show("a", [W], width=20)],
         "expect": {"width_last": {"a": 20},
                    "bounds": {"a": {"row": 11, "col": 30, "width": 20, "height": 1}},
                    "rows": {11: {"rect": (30, "X" * 20), "not_contains": ["X" * 21]}}}},
    ],
    "ansi": [
        {"ops": [show("a", [COMPLEX, COMPLEX, COMPLEX], width=60)],
         "expect": {"width_last": {"a": 60},
                    "bounds": {"a": {"row": 10, "col": 10, "width": 60, "height": 3}},
                    "rows": {10: {"contains": ["Some styled content", "link"]},
                             11: {"contains": ["Some styled content", "link"]},
                             12: {"contains": ["Some styled content", "link"]}}}},
    ],
    "styled": [
        {"ops": [show("a", ["OVERLAY"], width=20, anchor="center")],
         "expect": {"width_last": {"a": 20},
                    "bounds": {"a": {"row": 11, "col": 30, "width": 20, "height": 1}},
                    "rows": {0: {"contains": ["X" * 40]}, 11: {"contains": ["OVERLAY"]}}}},
    ],
    "osc": [
        {"ops": [show("b", ["OVERLAY-TEXT"], width=20, anchor="center")],
         "expect": {"width_last": {"b": 20},
                    "bounds": {"b": {"row": 11, "col": 30, "width": 20, "height": 1}},
                    "rows": {0: {"contains": ["See file.ts for details"]}, 11: {"contains": ["OVERLAY-TEXT"]}}}},
    ],
    "wide": [
        {"ops": [show("a", ["中文日本語한글テスト漢字"], width=15)],
         "expect": {"width_last": {"a": 15},
                    "bounds": {"a": {"row": 11, "col": 32, "width": 15, "height": 1}},
                    "rows": {11: {"contains": ["中文日本語한글"], "not_contains": ["テ", "漢"]}}}},
    ],
    "edge": [
        {"ops": [show("a", ["X" * 50], col=60, width=20)],
         "expect": {"width_last": {"a": 20},
                    "bounds": {"a": {"row": 11, "col": 60, "width": 20, "height": 1}},
                    "rows": {11: {"rect": (60, "X" * 20), "not_contains": ["X" * 21]}}}},
    ],
    "percent": [
        {"ops": [show("a", ["test"], width="50%")],
         "expect": {"width_last": {"a": 50},
                    "bounds": {"a": {"row": 11, "col": 25, "width": 50, "height": 1}},
                    "rows": {11: {"contains": ["test"]}}}},
        {"ops": [show("b", ["test"], width="10%", minWidth=30)],
         "expect": {"width_last": {"b": 30},
                    "bounds": {"b": {"row": 11, "col": 35, "width": 30, "height": 1}},
                    "rows": {11: {"contains": ["test"]}}}},
    ],
    "anchors": [
        {"ops": [show("a", ["TOP-LEFT"], anchor="top-left", width=10)],
         "expect": {"width_last": {"a": 10},
                    "bounds": {"a": {"row": 0, "col": 0, "width": 10, "height": 1}},
                    "rows": {0: {"startswith": "TOP-LEFT"}}}},
        {"ops": [hide("a"), show("b", ["BTM-RIGHT"], anchor="bottom-right", width=10)],
         "expect": {"bounds": {"b": {"row": 23, "col": 70, "width": 10, "height": 1},
                               "a": None},
                    "rows": {23: {"contains": ["BTM-RIGHT"], "endswith": "BTM-RIGHT"}}}},
        {"ops": [hide("b"), show("c", ["CENTERED"], anchor="top-center", width=10)],
         "expect": {"bounds": {"c": {"row": 0, "col": 35, "width": 10, "height": 1}},
                    "rows": {0: {"contains": ["CENTERED"], "index": {"CENTERED": 35}}}}},
    ],
    "margins": [
        {"ops": [show("a", ["NEG-MARGIN"], anchor="top-left", width=12,
                      margin={"top": -5, "left": -10, "right": 0, "bottom": 0})],
         "expect": {"bounds": {"a": {"row": 0, "col": 0, "width": 12, "height": 1}},
                    "rows": {0: {"startswith": "NEG-MARGIN"}}}},
        {"ops": [hide("a"), show("b", ["MARGIN"], anchor="top-left", width=10, margin=5)],
         "expect": {"bounds": {"b": {"row": 5, "col": 5, "width": 10, "height": 1}},
                    "rows": {0: {"not_contains": ["MARGIN"]},
                             4: {"not_contains": ["MARGIN"]},
                             5: {"contains": ["MARGIN"], "index": {"MARGIN": 5}}}}},
        {"ops": [hide("b"), show("c", ["MARGIN"], anchor="top-left", width=10,
                                margin={"top": 2, "left": 3, "right": 0, "bottom": 0})],
         "expect": {"bounds": {"c": {"row": 2, "col": 3, "width": 10, "height": 1}},
                    "rows": {2: {"contains": ["MARGIN"], "index": {"MARGIN": 3}}}}},
    ],
    "offset": [
        {"ops": [show("a", ["OFFSET"], anchor="top-left", width=10, offsetX=10, offsetY=5)],
         "expect": {"bounds": {"a": {"row": 5, "col": 10, "width": 10, "height": 1}},
                    "rows": {5: {"contains": ["OFFSET"], "index": {"OFFSET": 10}}}}},
    ],
    "percent-pos": [
        {"ops": [show("a", ["PCT"], width=10, row="50%", col="50%")],
         "expect": {"bounds": {"a": {"row": 11, "col": 35, "width": 10, "height": 1}},
                    "any_row": {"text": "PCT", "lo": 10, "hi": 13}}},
        {"ops": [hide("a"), show("b", ["TOP"], width=10, row="0%")],
         "expect": {"bounds": {"b": {"row": 0, "col": 35, "width": 10, "height": 1}},
                    "rows": {0: {"contains": ["TOP"]}}}},
        {"ops": [hide("b"), show("c", ["BOTTOM"], width=10, row="100%")],
         "expect": {"bounds": {"c": {"row": 23, "col": 35, "width": 10, "height": 1}},
                    "rows": {23: {"contains": ["BOTTOM"]}}}},
    ],
    "maxheight": [
        {"ops": [show("a", ["Line 1", "Line 2", "Line 3", "Line 4", "Line 5"], maxHeight=3)],
         "expect": {"width_last": {"a": 80},
                    "bounds": {"a": {"row": 10, "col": 0, "width": 80, "height": 3}},
                    "rows": {10: {"contains": ["Line 1"]},
                             11: {"contains": ["Line 2"]},
                             12: {"contains": ["Line 3"]}},
                    "screen": ["Line 4", "Line 5"]}},
    ],
    "maxheight-percent": [
        {"ops": [show("a", [f"L{n}" for n in range(1, 11)], maxHeight="50%")],
         "expect": {"width_last": {"a": 80},
                    "bounds": {"a": {"row": 2, "col": 0, "width": 80, "height": 5}},
                    "rows": {2: {"contains": ["L1"]},
                             3: {"contains": ["L2"]},
                             4: {"contains": ["L3"]},
                             5: {"contains": ["L4"]},
                             6: {"contains": ["L5"]}},
                    "screen": ["L6", "L7", "L8", "L9", "L10"]}},
    ],
    "absolute": [
        {"ops": [show("a", ["ABSOLUTE"], anchor="bottom-right", row=3, col=5, width=10)],
         "expect": {"bounds": {"a": {"row": 3, "col": 5, "width": 10, "height": 1}},
                    "rows": {3: {"contains": ["ABSOLUTE"], "index": {"ABSOLUTE": 5}}}}},
    ],
    "stacking": [
        {"ops": [show("a", ["FIRST-OVERLAY"], anchor="top-left", width=20),
                 show("b", ["SECOND"], anchor="top-left", width=10)],
         "expect": {"bounds": {"a": {"row": 0, "col": 0, "width": 20, "height": 1},
                               "b": {"row": 0, "col": 0, "width": 10, "height": 1}},
                    "rows": {0: {"contains": ["SECOND"]}}}},
        {"ops": [hide("b")],
         "expect": {"bounds": {"a": {"row": 0, "col": 0, "width": 20, "height": 1},
                               "b": None},
                    "rows": {0: {"contains": ["FIRST"], "startswith": "FIRST-OVERLAY"}}}},
    ],
    "positions": [
        {"ops": [show("a", ["TOP-LEFT"], anchor="top-left", width=15),
                 show("b", ["BTM-RIGHT"], anchor="bottom-right", width=15)],
         "expect": {"bounds": {"a": {"row": 0, "col": 0, "width": 15, "height": 1},
                               "b": {"row": 23, "col": 65, "width": 15, "height": 1}},
                    "rows": {0: {"contains": ["TOP-LEFT"]},
                             23: {"contains": ["BTM-RIGHT"]}}}},
    ],
}

# Every literal of the pinned suite: (line, title, scenario, status, evidence, reason).
# Cases without a scenario need TuiMainScreen APIs that the extension host does
# not expose; they are recorded as TypeScript-only.
CASES = [
    (54, "should truncate overlay lines that exceed declared width", "overflow", "verified",
     "src/extensions/custom-ui.mjs::show (truncateToWidth to the resolved width) and "
     "src/extensions/custom_ui.rs::Views::paint", None),
    (75, "should handle overlay with complex ANSI sequences without crashing", "ansi", "verified",
     "src/extensions/host.cjs::safeRendererLine and src/extensions/custom-ui.mjs::show", None),
    (96, "should handle overlay composited on styled base content", "styled", "divergent",
     "src/extensions/custom_ui.rs::Views::apply",
     "The styled header renders before the overlay opens. Pi keeps it visible under the overlay; Rust opens a dialog on a blank screen."),
    (123, "should handle wide characters at overlay boundary", "wide", "verified",
     "src/extensions/custom-ui.mjs::show (truncateToWidth wide-character path)", None),
    (141, "should handle overlay positioned at terminal edge", "edge", "verified",
     "src/extensions/custom-ui.mjs::show (width and col clamping)", None),
    (159, "should handle overlay on base content with OSC sequences", "osc", "divergent",
     "src/extensions/custom_ui.rs::Views::apply",
     "Both render the OSC 8 link before opening the overlay. Its label remains visible in Pi and disappears from the Rust screen."),
    (188, "should render overlay at percentage of terminal width", "percent", "verified",
     "src/extensions/custom-ui.mjs::show (size percentage of terminal columns)", None),
    (202, "should respect minWidth when widthPercent results in smaller width", "percent",
     "verified", "src/extensions/custom-ui.mjs::show (minWidth applied before clamping)", None),
    (218, "should position overlay at top-left", "anchors", "verified",
     "src/extensions/custom-ui.mjs::show (position anchor top/left)", None),
    (233, "should position overlay at bottom-right", "anchors", "verified",
     "src/extensions/custom-ui.mjs::show (position anchor bottom/right)", None),
    (251, "should position overlay at top-center", "anchors", "verified",
     "src/extensions/custom-ui.mjs::show (position anchor top/center)", None),
    (273, "should clamp negative margins to zero", "margins", "verified",
     "src/extensions/custom-ui.mjs::show (margin clamp)", None),
    (294, "should respect margin as number", "margins", "verified",
     "src/extensions/custom-ui.mjs::show (scalar margin expansion)", None),
    (315, "should respect margin object", "margins", "verified",
     "src/extensions/custom-ui.mjs::show (per-side margin object)", None),
    (338, "should apply offsetX and offsetY from anchor position", "offset", "verified",
     "src/extensions/custom-ui.mjs::show (offsetX/offsetY applied in locate)", None),
    (357, "should position with rowPercent and colPercent", "percent-pos", "verified",
     "src/extensions/custom-ui.mjs::show (row/col percentage of available space)", None),
    (382, "rowPercent 0 should position at top", "percent-pos", "verified",
     "src/extensions/custom-ui.mjs::show (row percentage 0)", None),
    (397, "rowPercent 100 should position at bottom", "percent-pos", "verified",
     "src/extensions/custom-ui.mjs::show (row percentage 100)", None),
    (414, "should truncate overlay to maxHeight", "maxheight", "verified",
     "src/extensions/custom-ui.mjs::show (maxHeight slice)", None),
    (434, "should truncate overlay to maxHeightPercent", "maxheight-percent", "verified",
     "src/extensions/custom-ui.mjs::show (maxHeight percentage of terminal rows)", None),
    (455, "row and col should override anchor", "absolute", "verified",
     "src/extensions/custom-ui.mjs::show (explicit row/col in locate)", None),
    (475, "should render multiple overlays with later ones on top", "stacking", "verified",
     "src/extensions/custom_ui.rs::Views::apply (layers repainted in creation order)", None),
    (500, "should handle overlays at different positions without interference", "positions",
     "verified", "src/extensions/custom_ui.rs::Views::apply (independent layer bounds)", None),
    (524, "should properly hide overlays in stack order", "stacking", "verified",
     "src/extensions/custom-ui.mjs::show (handle.hide) and src/extensions/custom_ui.rs::Views::apply",
     None),
    (558, "hideOverlay() leaves the cursor visible", None, "ts-only",
     "src/terminal.rs::Terminal::leave",
     "TuiBase.stop() followed by TuiBase.hideOverlay() is not reachable from the extension host, "
     "and the port has no TuiMainScreen stop lifecycle that owns overlay removal. Cursor restore "
     "happens when the dialog terminal leaves (src/terminal.rs::Terminal::leave always writes "
     "\\x1b[?25h), so the suite's stop-then-hideOverlay ordering cannot be reproduced; parity is "
     "not claimed."),
    (570, "overlay handle hide() leaves the cursor visible", None, "ts-only",
     "src/terminal.rs::Terminal::leave",
     "OverlayHandle.hide() after TuiBase.stop() is not reachable from the extension host: an "
     "extension handle can hide an overlay only while its command owns the terminal, and the port "
     "has no stop() lifecycle for the main screen. The observable end state (cursor visible when "
     "the dialog closes) is implemented by src/terminal.rs::Terminal::leave, but the ordered "
     "stop/hide sequence under test has no Rust equivalent; parity is not claimed."),
]


def die(message):
    print(f"overlay-options-parity: {message}", file=sys.stderr)
    raise SystemExit(1)


def oracle(suite):
    root = Path(suite).resolve().parents[3]
    started = time.monotonic()
    result = subprocess.run(
        ["node", "--test", "--test-reporter=tap", str(suite)],
        cwd=root, capture_output=True, text=True,
    )
    seconds = time.monotonic() - started
    if result.returncode != 0:
        die(f"upstream oracle failed ({result.returncode})\n{result.stdout[-4000:]}\n{result.stderr[-4000:]}")
    lines = result.stdout.splitlines()
    titles = []
    for index, line in enumerate(lines):
        match = re.match(r"^\s*(not ok|ok) (\d+) - (.*)$", line)
        if not match:
            continue
        title = match.group(3)
        block = "\n".join(lines[index:index + 6])
        kind = re.search(r"type: '(\w+)'", block)
        if kind and kind.group(1) == "test":
            titles.append((match.group(1) == "ok", title))
    counts = {}
    for key in ("tests", "suites", "pass", "fail", "cancelled", "skipped", "todo"):
        found = re.search(rf"^# {key} (\d+)$", result.stdout, re.MULTILINE)
        counts[key] = int(found.group(1)) if found else None
    duration = re.search(r"^# duration_ms ([0-9.]+)$", result.stdout, re.MULTILINE)
    if [title for _, title in titles] != [case[1] for case in CASES]:
        die("upstream literal titles or order changed")
    if any(ok is False for ok, _ in titles):
        die("upstream oracle has failing cases")
    expected = {"tests": len(CASES), "suites": 11, "pass": len(CASES),
                "fail": 0, "cancelled": 0, "skipped": 0, "todo": 0}
    if counts != expected:
        die(f"upstream oracle counts changed: {counts} != {expected}")
    literals = {case[1] for case in CASES}
    return {
        "titles": [title for _, title in titles],
        "counts": counts,
        "seconds": round(seconds, 3),
        "duration_ms": float(duration.group(1)) if duration else None,
        "generated": sum(1 for _, title in titles if title not in literals),
    }


def check(expect, observed):
    """Return the mismatches between one phase expectation and one observation."""
    problems = []
    overlays = observed.get("overlays", {})
    rows = observed.get("rows", [])
    for name, width in expect.get("width_last", {}).items():
        widths = overlays.get(name, {}).get("widths") or []
        if not widths or widths[-1] != width:
            problems.append(f"{name}: last render width {widths[-1] if widths else None} != {width}")
    for name, bounds in expect.get("bounds", {}).items():
        got = overlays.get(name, {}).get("bounds")
        if bounds is None:
            if got is not None:
                problems.append(f"{name}: expected no bounds, observed {got}")
            continue
        if got is None:
            problems.append(f"{name}: missing bounds (expected {bounds})")
            continue
        for key, value in bounds.items():
            if got.get(key) != value:
                problems.append(f"{name}.bounds.{key}: {got.get(key)} != {value}")
    for index, rules in expect.get("rows", {}).items():
        if index >= len(rows):
            problems.append(f"row {index}: missing (screen has {len(rows)} rows)")
            continue
        text = rows[index]
        trimmed = text.rstrip()
        for value in rules.get("contains", []):
            if value not in text:
                problems.append(f"row {index} lacks {value!r}: {text!r}")
        for value in rules.get("not_contains", []):
            if value in text:
                problems.append(f"row {index} contains {value!r}: {text!r}")
        starts = rules.get("startswith", [])
        for value in [starts] if isinstance(starts, str) else starts:
            if not text.startswith(value):
                problems.append(f"row {index} does not start with {value!r}: {text!r}")
        ends = rules.get("endswith", [])
        for value in [ends] if isinstance(ends, str) else ends:
            if not trimmed.endswith(value):
                problems.append(f"row {index} does not end with {value!r}: {trimmed!r}")
        for value, column in rules.get("index", {}).items():
            found = text.find(value)
            if found != column:
                problems.append(f"row {index}: {value!r} at column {found} != {column}: {text!r}")
        rect = rules.get("rect")
        if rect:
            column, value = rect
            found = text[column:column + len(value)]
            if found != value:
                problems.append(f"row {index}[{column}:{column + len(value)}] {found!r} != {value!r}")
    if "any_row" in expect:
        rule = expect["any_row"]
        lo, hi = rule["lo"], rule["hi"]
        if not any(rule["text"] in row for row in rows[lo:hi + 1]):
            problems.append(f"no row in {lo}..{hi} contains {rule['text']!r}")
    for value in expect.get("screen", []):
        hits = [index for index, row in enumerate(rows) if value in row]
        if hits:
            problems.append(f"screen contains {value!r} on rows {hits}")
    return problems


def run(exe, scenario, root, width, height):
    root = Path(root)
    root.mkdir(parents=True, exist_ok=True)
    (root / "ovl.cjs").write_text(FIXTURE)
    (root / "settings.json").write_text(json.dumps({"quietStartup": True}))
    blocks = SCENARIOS[scenario]
    (root / "script.json").write_text(json.dumps({"base": scenario if scenario in ("styled", "osc") else None, "blocks": [{"ops": block["ops"]} for block in blocks]}))
    proc = Pty(exe, ["--offline", "--tui-mode", "regular", "--no-session", "-e", "./ovl.cjs"],
               base_env(root), str(root), width, height)
    observations = []
    started = time.monotonic()

    def wait_for(name, timeout=30):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            proc.read_some(0.05)
            if (root / name).exists():
                return True
        raise AssertionError(f"{exe} timed out waiting for {name} ({bytes(proc.raw[-600:])!r})")

    def drain(quiet=0.05, attempts=4):
        for _ in range(attempts):
            if not proc.read_some(quiet):
                return

    try:
        if not proc.settle(0.5, 25):
            raise AssertionError(f"{exe} did not settle: {bytes(proc.raw[-800:])!r}")
        if scenario in ("styled", "osc"):
            marker = b"X" * 40 if scenario == "styled" else b"file.ts"
            if marker not in proc.raw:
                raise AssertionError(f"{exe}: {scenario} base never rendered")
        proc.send(b"/ovl\r")
        for index in range(1, len(blocks) + 1):
            wait_for(f"ready-{index}")
            drain()
            rows = [row["text"] for row in proc.screen.snapshot()]
            (root / f"next-{index}").touch()
            wait_for(f"phase-{index}.json")
            observed = json.loads((root / f"phase-{index}.json").read_text())
            observed["rows"] = rows
            observations.append(observed)
        wait_for("done", timeout=10)
    finally:
        proc.close()
    return observations, round(time.monotonic() - started, 3)


SIZES = {"maxheight-percent": (80, 10), "percent": (100, 24)}


def main(argv):
    args = argv[1:]
    json_path = None
    if "--json" in args:
        index = args.index("--json")
        if index + 1 >= len(args):
            die("--json needs a path")
        json_path = Path(args[index + 1])
        args = args[:index] + args[index + 2:]
    if len(args) != 3:
        die("usage: overlay-options-parity.py SUITE PI RUST [--json PATH]")
    suite, pi, rust = args[0], Path(args[1]).resolve(strict=True), Path(args[2]).resolve(strict=True)
    if Path(suite).name != "overlay-options.test.ts":
        die(f"unexpected suite {suite}")
    for label, path in (("pi", pi), ("rust", rust)):
        if not path.is_file():
            die(f"missing {label}: {path}")
    version = subprocess.run([str(pi), "--version"], capture_output=True, text=True)
    if version.returncode != 0 or version.stdout.strip() != "1.0.0":
        die(f"{pi} is not Pi 1.0.0: {version.stdout.strip()!r} {version.stderr.strip()!r}")

    started = time.monotonic()
    oracle_result = oracle(suite)
    scenario_rows = []
    failures = []
    scenario_seconds = {"pi": 0.0, "rust": 0.0}
    statuses = {}
    with tempfile.TemporaryDirectory(prefix="ovl-options-") as temp:
        for scenario, blocks in SCENARIOS.items():
            width, height = SIZES.get(scenario, (80, 24))
            runs = {}
            for label, exe in (("pi", pi), ("rust", rust)):
                observations, seconds = run(exe, scenario, Path(temp) / label / scenario, width, height)
                if len(observations) != len(blocks):
                    die(f"{scenario}: {label} returned {len(observations)} phases, expected {len(blocks)}")
                runs[label] = observations
                scenario_seconds[label] += seconds
            differences = []
            for index, block in enumerate(blocks, start=1):
                expected = block["expect"]
                pi_problems = check(expected, runs["pi"][index - 1])
                if pi_problems:
                    failures.append(
                        f"{scenario} phase {index}: Pi does not match the translated suite assertion "
                        f"({'; '.join(pi_problems)}); Pi={json.dumps(runs['pi'][index - 1])}")
                for problem in check(expected, runs["rust"][index - 1]):
                    differences.append(f"phase {index}: {problem}")
            statuses[scenario] = "verified" if not differences else "divergent"
            scenario_rows.append({
                "scenario": scenario,
                "size": [width, height],
                "status": statuses[scenario],
                "differences": differences,
                "pi": [{name: value for name, value in phase["overlays"].items()}
                       for phase in runs["pi"]],
                "rust": [{name: value for name, value in phase["overlays"].items()}
                         for phase in runs["rust"]],
            })

    for row in scenario_rows:
        declared = {status for line, _, scenario, status, _, _ in CASES if scenario == row["scenario"]}
        if declared and declared != {row["status"]}:
            failures.append(
                f"{row['scenario']}: declared {sorted(declared)} but observed {row['status']}: "
                f"{row['differences']}")
    covered = {scenario for _, _, scenario, _, _, _ in CASES if scenario}
    if covered != set(SCENARIOS):
        die(f"scenario table mismatch: {sorted(covered ^ set(SCENARIOS))}")
    for line, title, scenario, status, evidence, reason in CASES:
        path = evidence.split("::")[0]
        if not (Path(__file__).resolve().parents[2] / path).exists():
            die(f"case {line} cites missing evidence {path}")
        if status in ("divergent", "blocked", "ts-only") and not reason:
            die(f"case {line} needs a reason")
        if status == "verified" and scenario is None:
            die(f"case {line} is verified without a scenario")

    report = {
        "suite": SUITE,
        "pin": PIN,
        "argv": ["{python}", "tests/reference/overlay-options-parity.py",
                 "{suite}", "{pi}", "{rust}"],
        "command": "python3 tests/reference/overlay-options-parity.py {suite} {pi} {rust}",
        "production_path": (
            "src/extensions/custom-ui.mjs::show (overlay width, minWidth, maxHeight, margin, "
            "anchor, row/col percentage, offset and handle.hide resolution) with "
            "src/extensions/custom_ui.rs::Views::{apply,paint} and "
            "src/extensions/host.cjs::safeRendererLine"
        ),
        "oracle": {"seconds": oracle_result["seconds"],
                   "duration_ms": oracle_result["duration_ms"],
                   **oracle_result["counts"],
                   "generated_cases": oracle_result["generated"]},
        "seconds": round(time.monotonic() - started, 3),
        "timing": {"pi": round(scenario_seconds["pi"], 3),
                   "rust": round(scenario_seconds["rust"], 3)},
        "skipped": 0,
        "generated": oracle_result["generated"],
        "generated_cases": [],
        "scenarios": scenario_rows,
        "summary": {
            "literal_cases": len(CASES),
            "scenarios": len(SCENARIOS),
            "verified": sum(1 for _, _, _, status, _, _ in CASES if status == "verified"),
            "divergent": sum(1 for _, _, _, status, _, _ in CASES if status == "divergent"),
            "blocked": sum(1 for _, _, _, status, _, _ in CASES if status == "blocked"),
            "ts_only": sum(1 for _, _, _, status, _, _ in CASES if status == "ts-only"),
        },
        "notes": [
            "The oracle is the unmodified pinned suite: node --test --test-reporter=tap reports "
            "26 literal cases in 11 node:test suites, all passing with no skips, todo entries or "
            "generated registrations (26/26).",
            "The suite drives TuiMainScreen in process with StaticOverlay components, EmptyContent "
            "or styled base content and a CursorTrackingTerminal. Each scenario here replays the "
            "same OverlayOptions through the public extension API (ctx.ui.custom with overlay:true "
            "and overlayOptions) inside a real PTY, once with the official Pi 1.0.0 binary and once "
            "with pi-port, and compares the width passed to render(width), the handle's getBounds() "
            "row/col/width/height and the visible VT screen rows.",
            "A case is verified only when pi-port's observations equal the translated suite "
            "assertions and the Pi run matched them first; otherwise the adapter reports the exact "
            "differing phase. 16 scenarios cover the 24 executable literals.",
            "The styled and OSC 8 cases install the upstream base lines through an extension "
            "header. Their markers must appear before the overlay opens and remain visible while "
            "it is shown. Other geometry cases check the overlay bounds and content.",
            "The two cursor cases need TuiBase.stop() and hideOverlay()/handle.hide() ordering "
            "after stop, which the extension host never exposes; they are recorded as ts-only. The "
            "port's equivalent end state (cursor restored when the dialog terminal leaves) lives in "
            "src/terminal.rs::Terminal::leave.",
            "Reproduce with a dedicated Cargo target directory "
            "(CARGO_TARGET_DIR=<queue>/target-S0a457733ca cargo build --locked --bin pi-port, then "
            "pass that executable as {rust}); a queue-wide shared target can contain a pi-port "
            "built from another worktree.",
        ],
    }
    for line, title, scenario, status, evidence, reason in CASES:
        row = {"line": line, "title": title, "status": status, "evidence": evidence}
        if reason:
            row["reason"] = reason
        if scenario:
            row["scenario"] = scenario
        report.setdefault("cases", []).append(row)

    if json_path:
        json_path.parent.mkdir(parents=True, exist_ok=True)
        json_path.write_text(json.dumps(report, indent=2) + "\n")
    for line, title, scenario, status, evidence, reason in CASES:
        print(f"{line:>5}  {status:<10}  {title}")
    summary = report["summary"]
    print(f"\noracle {oracle_result['counts']['pass']}/{oracle_result['counts']['tests']} passed, "
          f"0 skipped, {oracle_result['generated']} generated; "
          f"{len(SCENARIOS)} scenarios: {summary['verified']} verified, "
          f"{summary['divergent']} divergent, {summary['ts_only']} ts-only")
    print(f"comparison_seconds {report['seconds']:.3f} "
          f"(pi {report['timing']['pi']:.3f}s, rust {report['timing']['rust']:.3f}s)")

    if failures:
        for failure in failures:
            print(f"FAIL {failure}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
