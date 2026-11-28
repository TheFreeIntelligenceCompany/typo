#!/usr/bin/env python3
"""Replay the pinned TUI Input suite through the public component on both hosts.

The upstream `packages/tui/test/input.test.ts` exercises the public
`@earendil-works/pi-tui` Input component directly.  This adapter keeps every
test body and assertion unchanged, provides only the public module imports, and
runs the suite in the official Pi extension host and in the Rust extension host.
It also replays the same component with a customized keybinding table, and can
rerun the older `ctx.ui.input` dialog probes to show that the native dialog
surface did not regress.

Usage:
  python3 tests/reference/tui-input-sdk.py \
    --upstream /tmp/pi-v100-tag-current \
    --pi /tmp/pi-v100-darwin-reference/pi/pi \
    --rust target/debug/pi-port [--write-report] [--skip-dialogs]
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re
import runpy
import subprocess
import time
import zlib

from reconcile_upstream_cases import extract_cases, PI_REVISION

HERE = Path(__file__).resolve().parent
sdk = runpy.run_path(str(HERE / "agent-sdk-suite.py"))
SUITE = "packages/tui/test/input.test.ts"
DIALOGS = HERE / "run-tui-input-suite.py"

REGISTER = r"""
import {writeFileSync} from "node:fs";
import * as tui from "@earendil-works/pi-tui";
const {Input, stripTerminalSequences, visibleWidth, getKeybindings} = tui;
const cases = [];
const describe = (_name, register) => register();
const it = (title, body) => cases.push({title, body});
"""

PUBLIC_EXPORT_CHECKS = r"""
{
    const require = (condition, label) => { if (!condition) throw new Error(label); };
    require(typeof Input === "function", "Input export");
    require(typeof stripTerminalSequences === "function", "stripTerminalSequences export");
    require(typeof visibleWidth === "function", "visibleWidth export");
    require(typeof getKeybindings === "function", "getKeybindings export");
    const manager = getKeybindings();
    require(typeof manager.setUserBindings === "function", "shared keybinding manager");
    require(Array.isArray(manager.getKeys("tui.editor.yank")), "default keybinding table");
}
"""

RUN = r"""
const results = [];
for (const {title, body} of cases) {
    try {
        await body();
        results.push({title, status: "verified"});
    } catch (error) {
        results.push({title, status: "divergent", reason: String(error && error.stack || error)});
    }
}
"""

# These probes are not extra upstream assertions.  They exercise public Input
# behavior named by the assignment but not covered by input.test.ts: Kitty
# printable input, chunked bracketed paste, and the focus cursor marker.  The
# customized-key probes prove that Input reads the host's shared binding table
# instead of hardcoded control bytes.
CUSTOM = r"""
const extraCases = [];
const extra = (title, body) => extraCases.push({title, body});
const fresh = (value) => {
    const input = new Input();
    if (value !== undefined) input.setValue(value);
    return input;
};
const endOf = (value) => {
    const input = fresh();
    input.handleInput(value);
    return input;
};

extra("Kitty printable CSI-u inserts text", () => {
    const input = fresh();
    input.handleInput("\x1b[97u");
    input.handleInput("\x1b[233u");
    assert.strictEqual(input.getValue(), "aé");
});

extra("bracketed paste is buffered across chunks", () => {
    const input = fresh();
    input.handleInput("\x1b[200~hello");
    input.handleInput(" world\x1b[201~tail");
    assert.strictEqual(input.getValue(), "hello worldtail");
});

extra("focused empty input renders the cursor marker", () => {
    const input = new Input({placeholder: "Find transcript"});
    input.focused = true;
    assert.ok(input.render(20)[0].includes("\x1b_pi:c\x07"), "missing cursor marker");
    input.focused = false;
    assert.ok(!input.render(20)[0].includes("\x1b_pi:c\x07"), "unexpected cursor marker");
});

const customized = [];
const customizedCase = (title, bindings, body) => customized.push({title, bindings, body});
customizedCase("custom submit", {"tui.input.submit": "ctrl+s"}, () => {
    const input = fresh("ok");
    let submitted;
    input.onSubmit = value => { submitted = value; };
    input.handleInput("\x13");
    assert.strictEqual(submitted, "ok");
});
customizedCase("custom cancel", {"tui.select.cancel": "ctrl+q"}, () => {
    const input = fresh("keep");
    let cancelled = false;
    input.onEscape = () => { cancelled = true; };
    input.handleInput("\x11");
    assert.strictEqual(cancelled, true);
    assert.strictEqual(input.getValue(), "keep");
});
customizedCase("custom undo", {"tui.editor.undo": "alt+z"}, () => {
    const input = endOf("abc");
    input.handleInput("\x1bz");
    assert.strictEqual(input.getValue(), "");
});
customizedCase("custom delete char backward", {"tui.editor.deleteCharBackward": "alt+h"}, () => {
    const input = endOf("ab");
    input.handleInput("\x1bh");
    assert.strictEqual(input.getValue(), "a");
});
customizedCase("custom delete char forward", {"tui.editor.deleteCharForward": "alt+l"}, () => {
    const input = endOf("ab");
    input.handleInput("\x01");
    input.handleInput("\x1bl");
    assert.strictEqual(input.getValue(), "b");
});
customizedCase("custom delete word backward", {"tui.editor.deleteWordBackward": "alt+w"}, () => {
    const input = endOf("hello world");
    input.handleInput("\x1bw");
    assert.strictEqual(input.getValue(), "hello ");
});
customizedCase("custom delete word forward", {"tui.editor.deleteWordForward": "alt+g"}, () => {
    const input = endOf("hello world");
    input.handleInput("\x01");
    input.handleInput("\x1bg");
    assert.strictEqual(input.getValue(), " world");
});
customizedCase("custom delete to line start", {"tui.editor.deleteToLineStart": "alt+u"}, () => {
    const input = endOf("hello");
    input.handleInput("\x1bu");
    assert.strictEqual(input.getValue(), "");
});
customizedCase("custom delete to line end", {"tui.editor.deleteToLineEnd": "alt+k"}, () => {
    const input = endOf("hello");
    input.handleInput("\x01");
    input.handleInput("\x1bk");
    assert.strictEqual(input.getValue(), "");
});
customizedCase("custom yank", {"tui.editor.yank": "alt+t"}, () => {
    const input = endOf("hello world");
    input.handleInput("\x17");
    input.handleInput("\x1bt");
    assert.strictEqual(input.getValue(), "hello world");
});
customizedCase("custom yank-pop", {"tui.editor.yankPop": "alt+p"}, () => {
    const input = fresh();
    input.handleInput("hello");
    input.handleInput("\x17");
    input.handleInput("world");
    input.handleInput("\x17");
    input.handleInput("\x19");
    input.handleInput("\x1bp");
    assert.strictEqual(input.getValue(), "hello");
});
customizedCase("custom cursor left", {"tui.editor.cursorLeft": "ctrl+l"}, () => {
    const input = endOf("ab");
    input.handleInput("\x0c");
    input.handleInput("\x7f");
    assert.strictEqual(input.getValue(), "b");
});
customizedCase("custom cursor right", {"tui.editor.cursorRight": "ctrl+r"}, () => {
    const input = endOf("ab");
    input.handleInput("\x01");
    input.handleInput("\x12");
    input.handleInput("X");
    assert.strictEqual(input.getValue(), "aXb");
});
customizedCase("custom cursor line start", {"tui.editor.cursorLineStart": "alt+a"}, () => {
    const input = endOf("ab");
    input.handleInput("\x1ba");
    input.handleInput("X");
    assert.strictEqual(input.getValue(), "Xab");
});
customizedCase("custom cursor line end", {
    "tui.editor.cursorLineStart": "alt+a",
    "tui.editor.cursorLineEnd": "alt+e",
}, () => {
    const input = endOf("ab");
    input.handleInput("\x1ba");
    input.handleInput("\x1be");
    input.handleInput("X");
    assert.strictEqual(input.getValue(), "abX");
});
customizedCase("custom cursor word left", {"tui.editor.cursorWordLeft": "alt+x"}, () => {
    const input = endOf("hello world");
    input.handleInput("\x1bx");
    input.handleInput("X");
    assert.strictEqual(input.getValue(), "hello Xworld");
});
customizedCase("custom cursor word right", {"tui.editor.cursorWordRight": "alt+c"}, () => {
    const input = endOf("hello world");
    input.handleInput("\x01");
    input.handleInput("\x1bc");
    input.handleInput("X");
    assert.strictEqual(input.getValue(), "helloX world");
});

const record = (prefix, {title, status, reason}) => results.push({
    title: prefix + title, status, ...(reason ? {reason} : {}),
});
for (const {title, body} of extraCases) {
    try {
        body();
        record("extra: ", {title, status: "verified"});
    } catch (error) {
        record("extra: ", {title, status: "divergent", reason: String(error && error.stack || error)});
    }
}
for (const {title, bindings, body} of customized) {
    try {
        getKeybindings().setUserBindings(bindings);
        body();
        record("custom key: ", {title, status: "verified"});
    } catch (error) {
        record("custom key: ", {title, status: "divergent", reason: String(error && error.stack || error)});
    } finally {
        getKeybindings().setUserBindings({});
    }
}
writeFileSync("results.json", JSON.stringify(results));
export default function () {}
"""

DEPENDENCIES = {
    "component": "src/extensions/render-components.mjs::Input",
    "kill-ring": "src/extensions/render-components.mjs::KillRing + Input.deleteWordBackwards/deleteWordForward/deleteToLineStart/deleteToLineEnd/yank/yankPop",
    "undo": "src/extensions/render-components.mjs::UndoStack + Input.pushUndo/undo",
    "word-navigation": "src/extensions/render-components.mjs::findWordBackward/findWordForward",
    "render": "src/extensions/render-components.mjs::Input.render + vendor/pi-tui/text.mjs::visibleWidth/sliceByColumn/truncateToWidth",
    "key-decoding": "vendor/pi-tui/keys.mjs::matchesKey/decodeKittyPrintable",
    "keybindings": "src/extensions/custom-ui.mjs::createKeybindings via globalThis[Symbol.for('pi-port.select-keybindings')]",
    "paste": "src/extensions/render-components.mjs::Input.handleInput/handlePaste",
}

RENDER_TITLES = ("render", "placeholder", "CJK", "horizontally scrolling")
KILL_TITLES = ("kill ring", "Ctrl+W", "Ctrl+U", "Ctrl+K", "Ctrl+Y", "Alt+Y", "Alt+D", "yank")


def case_dependencies(title):
    deps = ["component", "key-decoding", "keybindings"]
    if any(marker in title for marker in RENDER_TITLES):
        deps += ["render"]
    if any(marker in title for marker in KILL_TITLES):
        deps += ["kill-ring", "word-navigation"]
    if "undo" in title.lower() or "cursor movement starts new undo unit" in title:
        deps += ["undo"]
    if "paste" in title.lower():
        deps += ["paste", "undo"]
    return deps


def custom_dependencies(title):
    if title.startswith("custom key:"):
        deps = ["component", "key-decoding", "keybindings"]
        lower = title.lower()
        if "undo" in lower:
            deps.append("undo")
        if "delete word" in lower or "yank" in lower:
            deps += ["kill-ring", "word-navigation"]
        if "cursor word" in lower:
            deps.append("word-navigation")
        return deps
    if "Kitty" in title:
        return ["component", "key-decoding"]
    if "paste" in title:
        return ["component", "paste", "undo"]
    if "focused" in title:
        return ["component", "render"]
    return ["component"]


def host_source(suite):
    body = sdk["strip_types"](suite.read_text())
    for item in ('import { describe, it } from "node:test";',
                 'import { Input } from "../src/components/input.ts";',
                 'import { stripTerminalSequences, visibleWidth } from "../src/utils.ts";'):
        if item not in body:
            raise ValueError(f"missing expected pinned import: {item}")
        body = body.replace(item, "")
    if 'from "../' in body:
        raise ValueError("unexpected internal import in pinned suite")
    return REGISTER + PUBLIC_EXPORT_CHECKS + body + "\n" + RUN + CUSTOM


def deflated_size(data):
    compressor = zlib.compressobj(6, zlib.DEFLATED, -15)
    return len(compressor.compress(data) + compressor.flush())


def bundle_delta(root):
    current = (root / "src/extensions/render-components.mjs").read_bytes()
    base = subprocess.check_output(
        ["git", "-C", str(root), "show", "main:src/extensions/render-components.mjs"])
    return {
        "renderComponentsBytes": len(current),
        "deltaBytes": len(current) - len(base),
        "standaloneDeflatedBytes": deflated_size(current),
        "standaloneDeflatedDeltaBytes": deflated_size(current) - deflated_size(base),
    }


def run_dialogs(upstream, pi, rust):
    if not DIALOGS.exists():
        return {"status": "skipped", "reason": "tests/reference/run-tui-input-suite.py is absent"}
    prior = runpy.run_path(str(DIALOGS))
    probes = prior["PROBES"]
    modes = ["regular", "fullscreen"]
    result = subprocess.run(
        ["python3", str(DIALOGS), "--upstream", str(upstream), "--suite", SUITE,
         "--pi", str(pi), "--rust", str(rust)],
        cwd=HERE.parents[1], text=True, capture_output=True)
    output = (result.stdout + result.stderr).strip().splitlines()
    tail = "\n".join(output[-6:])
    if result.returncode:
        return {"status": "divergent", "reason": tail}
    return {"status": "verified", "modes": modes,
            "valueCases": len({probe[1] for probe in probes}),
            "renderOnlyCases": len(prior["RENDER_CASES"]),
            "probes": len(probes),
            "caseComparisons": len({probe[1] for probe in probes}) * len(modes) * 2,
            "valueComparisons": len(probes) * len(modes) * 2,
            "evidence": "tests/reference/run-tui-input-suite.py"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path)
    parser.add_argument("--pi", required=True, type=Path)
    parser.add_argument("--rust", required=True, type=Path)
    parser.add_argument("--write-report", action="store_true")
    parser.add_argument("--skip-dialogs", action="store_true")
    parser.add_argument("--timeout", type=int, default=90)
    args = parser.parse_args()
    started = time.monotonic()
    upstream = args.upstream.resolve(strict=True)
    suite = upstream / SUITE
    pin = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if pin != PI_REVISION:
        raise ValueError(f"unexpected upstream revision {pin}")
    subprocess.run(["git", "-C", upstream, "diff", "--exit-code", pin, "--", SUITE], check=True)

    oracle = subprocess.check_output(
        ["node", "--test", "--test-reporter=tap", str(suite)], cwd=upstream, text=True)
    cases = extract_cases(suite)
    if f"# pass {len(cases)}\n" not in oracle:
        raise ValueError(f"pinned Node runner did not pass all {len(cases)} cases:\n{oracle}")

    text = host_source(suite)
    results = {}
    for name, binary in (("Pi", args.pi), ("Rust", args.rust)):
        rows, _ = sdk["execute"](binary, text, args.timeout)
        titles = [row["title"] for row in rows]
        expected = [title for title, _ in cases]
        if titles[:len(expected)] != expected:
            raise ValueError(f"{name} registrations differ from the pinned suite")
        if len(rows) <= len(expected):
            raise ValueError(f"{name} did not run the extended probes")
        results[name] = rows

    report_cases = []
    failed = False
    for index, (title, line) in enumerate(cases):
        pi = results["Pi"][index]
        rust = results["Rust"][index]
        row = {"title": title, "line": line, "dependencies": case_dependencies(title)}
        if pi["status"] == rust["status"] == "verified":
            row.update(status="verified", evidence="tests/reference/tui-input-sdk.py::public Input")
        else:
            failed = True
            row.update(status="divergent", reason=f"Pi: {pi} | Rust: {rust}")
            print(title, pi, rust, flush=True)
        report_cases.append(row)

    if len(results["Pi"]) != len(results["Rust"]):
        raise ValueError("hosts ran a different number of extended probes")
    custom_rows = []
    for pi, rust in zip(results["Pi"][len(cases):], results["Rust"][len(cases):]):
        if pi["title"] != rust["title"]:
            raise ValueError("host result order differs for extended probes")
        row = {"title": pi["title"], "dependencies": custom_dependencies(pi["title"])}
        if pi["status"] == rust["status"] == "verified":
            row.update(status="verified", evidence="tests/reference/tui-input-sdk.py::extended probe")
        else:
            failed = True
            row.update(status="divergent", reason=f"Pi: {pi} | Rust: {rust}")
            print(pi["title"], pi, rust, flush=True)
        custom_rows.append(row)

    if failed:
        raise SystemExit(1)

    dialog = ({"status": "skipped"} if args.skip_dialogs
              else run_dialogs(upstream, args.pi, args.rust))
    if dialog.get("status") == "divergent":
        raise SystemExit("native dialog regression:\n" + dialog["reason"])

    if args.write_report:
        label = "S" + hashlib.sha256(SUITE.encode()).hexdigest()[:10]
        path = HERE / "upstream-suites" / (label + ".json")
        customized = [row for row in custom_rows if row["title"].startswith("custom key: ")]
        extra = [row for row in custom_rows if row["title"].startswith("extra: ")]
        report = {
            "suite": SUITE,
            "pin": pin,
            "argv": ["{python}", "tests/reference/tui-input-sdk.py",
                     "--upstream", "{upstream}", "--pi", "{pi}", "--rust", "{rust}"],
            "command": "{python} tests/reference/tui-input-sdk.py --upstream {upstream} --pi {pi} --rust {rust}",
            "seconds": round(time.monotonic() - started, 1),
            "surface": "public new Input() from @earendil-works/pi-tui",
            "production_path": "src/extensions/render-components.mjs::Input (ported packages/tui/src/components/input.ts) with vendor/pi-tui/text.mjs, vendor/pi-tui/keys.mjs and the host shared keybinding manager",
            "oracle": {"tests": len(cases), "pass": len(cases), "fail": 0, "skipped": 0},
            "summary": {
                "publicInputCases": len(report_cases),
                "verified": sum(row["status"] == "verified" for row in report_cases),
                "divergent": sum(row["status"] != "verified" for row in report_cases),
                "customizedKeyCases": len(customized),
                "extraProbes": len(extra),
                "comparisons": (len(report_cases) + len(custom_rows)) * 2,
                "dialogValueCases": dialog.get("valueCases", 0),
                "dialogValueComparisons": dialog.get("valueComparisons", 0),
            },
            "dependencies": DEPENDENCIES,
            "bundle": {**bundle_delta(HERE.parents[1]), "baseline": "main:src/extensions/render-components.mjs"},
            "cases": report_cases,
            "customizedKeyCases": customized,
            "extraProbes": extra,
            "dialogEvidence": dialog,
            "notes": [
                "The oracle is the unmodified pinned suite: node --test --test-reporter=tap reports 36 literal cases, all passing with no skips or todo entries.",
                "All 36 cases are replayed unchanged except for import specifiers; new Input() is the public class exported by the host's @earendil-works/pi-tui module.",
                "The component is a line-for-line port of packages/tui/src/components/input.ts. KillRing, UndoStack and word navigation are private helpers in the same module; width and key helpers reuse the existing vendor/pi-tui/text.mjs and vendor/pi-tui/keys.mjs.",
                "Input reads the host's shared keybinding manager installed at globalThis[Symbol.for('pi-port.select-keybindings')]. 17 customized-key probes override submit, cancel and every editor action, proving no control bytes are hardcoded.",
                "Three extra probes cover Kitty CSI-u printable input, buffered bracketed paste across chunks, and the focus cursor marker.",
                "Dialog evidence is supplemental: the prior ctx.ui.input probe set is replayed through the native dialog entry point in regular and fullscreen modes. It is not used to claim the three Input.render cases; those are verified directly against public Input above.",
                "Build with an isolated CARGO_TARGET_DIR=<queue>/target/DF49-public-input; a queue-wide shared target can contain a pi-port built from another worktree.",
                "No edits to main; the runtime change and this evidence live only on the assignment branch.",
            ],
            "generated_cases": [],
        }
        path.write_text(json.dumps(report, indent=2) + "\n")
        print(f"wrote {path}")
    print(f"input: {len(report_cases)} public cases, {len(custom_rows)} extended probes "
          f"verified on Pi and Rust; dialogs: {dialog.get('status')}")


if __name__ == "__main__":
    main()
