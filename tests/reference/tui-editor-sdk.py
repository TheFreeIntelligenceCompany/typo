#!/usr/bin/env python3
"""Replay the pinned Editor suite through the public component on both hosts.

The upstream `packages/tui/test/editor.test.ts` exercises the public
`@earendil-works/pi-tui` Editor component directly.  This adapter keeps every
test body and assertion unchanged, supplies only the public module imports, and
runs the suite in the official Pi extension host and in the Rust extension host.

The Rust host now ships the real Pi 1.0.0 editor in
`vendor/pi-tui/editor.mjs`.  The native receipt
`S7c1a0a9c6f.json` still records the Rust editor replay; this receipt records
the public JavaScript Editor object at the extension boundary.

Usage:
  python3 tests/reference/tui-editor-sdk.py \
    --upstream /tmp/pi-v100-tag-current \
    --pi /tmp/pi-v100-darwin-reference/pi/pi \
    --rust target/debug/pi-port [--write-report]
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re
import runpy
import subprocess
import tempfile
import time

from reconcile_upstream_cases import extract_cases, PI_REVISION

HERE = Path(__file__).resolve().parent
sdk = runpy.run_path(str(HERE / "agent-sdk-suite.py"))
SUITE = "packages/tui/test/editor.test.ts"
RECEIPT = "S7540b12cfe.json"

REGISTER = r"""
import * as tui from "@earendil-works/pi-tui";
const {Editor, CombinedAutocompleteProvider, visibleWidth, getKeybindings} = tui;

// The upstream test imports this helper from a private module.
const {wordWrapLine} = await import(PRIVATE_HELPER_URL);

class VirtualTerminal {
    constructor(columns, rows) {
        this.columns = columns;
        this.rows = rows;
    }
}
class TuiMainScreen {
    constructor(terminal) {
        this.terminal = terminal;
    }
    requestRender() {}
    setFocus() {}
}

// test-themes.ts uses chalk only for presentation.  Every assertion either
// strips ANSI codes or supplies its own borderColor, so identity styling keeps
// the pinned assertions intact on both hosts.
const defaultEditorTheme = {
    borderColor: text => text,
    selectList: {
        selectedPrefix: text => text,
        selectedText: text => text,
        description: text => text,
        scrollInfo: text => text,
        noMatch: text => text,
    },
};

function createTimerMock() {
    const originalSetTimeout = globalThis.setTimeout;
    const originalClearTimeout = globalThis.clearTimeout;
    let now = 0;
    let nextId = 1;
    let enabled = false;
    const timers = new Map();
    const fakeSetTimeout = (callback, delay = 0, ...args) => {
        const id = nextId++;
        timers.set(id, {id, at: now + Math.max(0, Number(delay) || 0), callback, args});
        return id;
    };
    const fakeClearTimeout = id => {
        timers.delete(id);
    };
    const restore = () => {
        if (!enabled) return;
        globalThis.setTimeout = originalSetTimeout;
        globalThis.clearTimeout = originalClearTimeout;
        enabled = false;
        timers.clear();
    };
    const runDue = () => {
        for (let guard = 0; guard < 10000; guard++) {
            let due = null;
            for (const timer of timers.values()) {
                if (timer.at > now) continue;
                if (!due || timer.at < due.at || (timer.at === due.at && timer.id < due.id)) due = timer;
            }
            if (!due) return;
            timers.delete(due.id);
            due.callback(...due.args);
        }
        throw new Error("timer queue did not drain");
    };
    return {
        enable() {
            restore();
            now = 0;
            nextId = 1;
            timers.clear();
            globalThis.setTimeout = fakeSetTimeout;
            globalThis.clearTimeout = fakeClearTimeout;
            enabled = true;
        },
        tick(milliseconds) {
            if (!enabled) throw new Error("mock timers are not enabled");
            now += milliseconds;
            runDue();
        },
        runAll() {
            if (!enabled) throw new Error("mock timers are not enabled");
            if (timers.size) now = Math.max(...[...timers.values()].map(timer => timer.at));
            runDue();
        },
        setTime(milliseconds) {
            now = milliseconds;
        },
        reset() {
            now = 0;
            timers.clear();
        },
        restore,
        get now() { return now; },
    };
}

const cases = [];
const describe = (_name, register) => register();
const it = (title, body) => cases.push({title, body});
"""

RUN = r"""
const results = [];
for (const {title, body} of cases) {
    const cleanups = [];
    const timers = createTimerMock();
    const context = {
        after: cleanup => cleanups.push(cleanup),
        mock: {timers},
    };
    try {
        await body(context);
        results.push({title, status: "verified"});
    } catch (error) {
        results.push({title, status: "divergent", reason: String(error && error.stack || error)});
    } finally {
        timers.restore();
        for (const cleanup of cleanups.reverse()) {
            try { await cleanup(); } catch (error) {
                results.at(-1).status = "divergent";
                results.at(-1).reason ??= String(error && error.stack || error);
            }
        }
    }
}
"""

# Public-surface probes named by the assignment.  They are supplemental to the
# 192 pinned assertions, not substitutes for them.
CUSTOM = r"""
const extra = [];
const addExtra = (title, body, dependencies = ["component"]) => extra.push({title, body, dependencies});

addExtra("public Editor inserts, emits change and renders the cursor", () => {
    const editor = new Editor(createTestTUI(), defaultEditorTheme);
    const changes = [];
    editor.onChange = text => changes.push(text);
    editor.handleInput("a");
    editor.handleInput("b");
    assert.strictEqual(editor.getText(), "ab");
    assert.deepStrictEqual(changes, ["a", "ab"]);
    assert.deepStrictEqual(editor.getCursor(), {line: 0, col: 2});
    editor.focused = true;
    assert.ok(editor.render(20)[1].includes("\x1b_pi:c\x07"), "missing cursor marker");
});

addExtra("public Editor uses the shared keybinding table", () => {
    const editor = new Editor(createTestTUI(), defaultEditorTheme);
    editor.handleInput("hello world");
    editor.handleInput("\x17");
    assert.strictEqual(editor.getText(), "hello ");
    assert.deepStrictEqual(getKeybindings().getKeys("tui.editor.deleteWordBackward"), ["ctrl+w", "alt+backspace"]);
}, ["component", "key-decoding", "keybindings", "kill-ring"]);

addExtra("wordWrapLine is private and splits on the pinned boundaries", () => {
    assert.strictEqual("wordWrapLine" in tui, false);
    assert.deepStrictEqual(wordWrapLine("hello world", 7).map(chunk => chunk.text), ["hello ", "world"]);
});

addExtra("public CombinedAutocompleteProvider is constructible", () => {
    assert.strictEqual(typeof CombinedAutocompleteProvider, "function");
    const provider = new CombinedAutocompleteProvider([], process.cwd());
    assert.strictEqual(typeof provider.getSuggestions, "function");
    assert.strictEqual(typeof provider.applyCompletion, "function");
});

addExtra("public visibleWidth agrees across hosts", () => {
    assert.strictEqual(visibleWidth("a"), 1);
    assert.strictEqual(visibleWidth("文档"), 4);
});

const record = (prefix, {title, status, reason}) => results.push({
    title: prefix + title, status, ...(reason ? {reason} : {}),
});
for (const {title, body} of extra) {
    try {
        await body();
        record("extra: ", {title, status: "verified"});
    } catch (error) {
        record("extra: ", {title, status: "divergent", reason: String(error && error.stack || error)});
    }
}
writeFileSync("results.json", JSON.stringify(results));
export default function () {}
"""

DEPENDENCIES = {
    "component": "vendor/pi-tui/editor.mjs::Editor (Pi 1.0.0 editor.ts)",
    "autocomplete": "vendor/pi-tui/editor.mjs::CombinedAutocompleteProvider (Pi 1.0.0 autocomplete.ts)",
    "select-list": "vendor/pi-tui/editor.mjs::EditorSelectList (Pi 1.0.0 select-list.ts)",
    "wrap": "vendor/pi-tui/editor.mjs::wordWrapLine",
    "render": "vendor/pi-tui/editor.mjs::Editor.render + vendor/pi-tui/text.mjs::visibleWidth/sliceByColumn",
    "key-decoding": "vendor/pi-tui/keys.mjs::matchesKey/decodePrintableKey/decodeKittyPrintable",
    "keybindings": "src/extensions/render-components.mjs::getKeybindings via globalThis[Symbol.for('pi-port.select-keybindings')]",
    "kill-ring": "src/extensions/render-components.mjs::KillRing",
    "undo": "src/extensions/render-components.mjs::UndoStack",
    "word-navigation": "src/extensions/render-components.mjs::findWordBackward/findWordForward",
    "paste": "vendor/pi-tui/editor.mjs::Editor paste tracking and bracketed paste buffering",
    "themes": "tests/reference/tui-editor-sdk.py::identity defaultEditorTheme (real EditorTheme shape)",
    "test-tui": "tests/reference/tui-editor-sdk.py::VirtualTerminal/TuiMainScreen shims (requestRender + terminal.rows)",
    "timers": "tests/reference/tui-editor-sdk.py::createTimerMock (setTimeout/clearTimeout queue with tick)",
}

WRAP_TITLES = ("wordWrapLine", "wrap", "Wrapping", "wraps", "preserves whitespace")
AUTOCOMPLETE_TITLES = ("completion", "autocomplete", "Autocomplete", "provider", "suggestion", "Tab", "complete", "CombinedAutocomplete")
PASTE_TITLES = ("paste", "Paste", "bracketed")
UNDO_TITLES = ("undo", "Undo", "Ctrl+-")
KILL_TITLES = ("kill", "Ctrl+W", "Ctrl+U", "Ctrl+K", "Ctrl+Y", "Alt+Y", "Alt+D", "yank", "delete word", "Delete word")


def case_dependencies(title):
    deps = ["component", "key-decoding", "keybindings", "themes", "test-tui", "timers"]
    if any(marker in title for marker in WRAP_TITLES):
        deps += ["wrap", "render"]
    else:
        deps.append("render")
    if any(marker in title for marker in AUTOCOMPLETE_TITLES):
        deps += ["autocomplete", "select-list", "render"]
    if any(marker in title for marker in PASTE_TITLES):
        deps.append("paste")
    if any(marker in title for marker in UNDO_TITLES):
        deps.append("undo")
    if any(marker in title for marker in KILL_TITLES):
        deps += ["kill-ring", "word-navigation"]
    return deps


def extra_dependencies(title):
    if title.startswith("extra: public Editor uses"):
        return ["component", "key-decoding", "keybindings", "kill-ring"]
    if title.startswith("extra: wordWrapLine"):
        return ["wrap"]
    if title.startswith("extra: public CombinedAutocompleteProvider"):
        return ["autocomplete", "select-list"]
    if title.startswith("extra: public visibleWidth"):
        return ["render"]
    return ["component", "render", "themes", "test-tui"]


IMPORT_RE = re.compile(r'(?m)^import\s[^\n]*from\s"(?:node:test|\.\.?/)[^"]*";\s*$')
TYPE_ONLY_RE = re.compile(r"(?m)^\s*import type\s[^\n]*$")


def host_source(suite, helper):
    body = sdk["strip_types"](suite.read_text())
    body = IMPORT_RE.sub("", body)
    body = TYPE_ONLY_RE.sub("", body)
    if 'from "../' in body or 'from "./' in body:
        raise ValueError("unexpected internal import in pinned suite")
    register = REGISTER.replace(
        "PRIVATE_HELPER_URL", json.dumps(helper.as_uri()),
    )
    return register + "\n" + body + "\n" + RUN + "\n" + CUSTOM


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path)
    parser.add_argument("--pi", required=True, type=Path)
    parser.add_argument("--rust", required=True, type=Path)
    parser.add_argument("--write-report", action="store_true")
    parser.add_argument("--timeout", type=int, default=180)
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

    results = {}
    repo = HERE.parents[1]
    modules = json.loads((repo / "src/extensions/modules.json").read_text())
    with tempfile.TemporaryDirectory() as directory:
        private_module = Path(directory).resolve() / "editor-helper.mjs"
        sources = [(repo / path).read_text() for path in modules["renderComponents"]]
        private_module.write_text("\n".join([*sources, "export {wordWrapLine};"]))
        for name, binary in (("Pi", args.pi), ("Rust", args.rust)):
            helper = upstream / "packages/tui/src/components/editor.ts" if name == "Pi" else private_module
            text = host_source(suite, helper)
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
            row.update(status="verified", evidence="tests/reference/tui-editor-sdk.py::public Editor")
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
        row = {"title": pi["title"], "dependencies": extra_dependencies(pi["title"])}
        if pi["status"] == rust["status"] == "verified":
            row.update(status="verified", evidence="tests/reference/tui-editor-sdk.py::public surface probe")
        else:
            failed = True
            row.update(status="divergent", reason=f"Pi: {pi} | Rust: {rust}")
            print(pi["title"], pi, rust, flush=True)
        custom_rows.append(row)

    if failed:
        raise SystemExit(1)

    if args.write_report:
        path = HERE / "upstream-suites" / RECEIPT
        report = {
            "suite": SUITE,
            "pin": pin,
            "argv": ["{python}", "tests/reference/tui-editor-sdk.py",
                     "--upstream", "{upstream}", "--pi", "{pi}", "--rust", "{rust}"],
            "command": "{python} tests/reference/tui-editor-sdk.py --upstream {upstream} --pi {pi} --rust {rust}",
            "seconds": round(time.monotonic() - started, 1),
            "surface": "public new Editor() from @earendil-works/pi-tui",
            "production_path": "vendor/pi-tui/editor.mjs (Pi 1.0.0 components/editor.ts + autocomplete.ts + components/select-list.ts) with vendor/pi-tui/text.mjs, vendor/pi-tui/keys.mjs and the host shared keybinding manager",
            "oracle": {"tests": len(cases), "pass": len(cases), "fail": 0, "skipped": 0},
            "summary": {
                "publicEditorCases": len(report_cases),
                "verified": sum(row["status"] == "verified" for row in report_cases),
                "divergent": sum(row["status"] != "verified" for row in report_cases),
                "extraProbes": len(custom_rows),
                "comparisons": (len(report_cases) + len(custom_rows)) * 2,
            },
            "dependencies": DEPENDENCIES,
            "cases": report_cases,
            "extraProbes": custom_rows,
            "notes": [
                "The oracle is the unmodified pinned suite: node --test --test-reporter=tap reports 192 literal cases, all passing with no skips or todo entries.",
                "All 192 cases are replayed unchanged except for import specifiers; new Editor() is the public class exported by the host's @earendil-works/pi-tui module.",
                "The component is the Pi 1.0.0 editor, autocomplete provider and select list with TypeScript types stripped. KillRing, UndoStack, word navigation and fuzzy matching are the existing private helpers in the host bundle; width and key helpers reuse vendor/pi-tui/text.mjs and vendor/pi-tui/keys.mjs.",
                "Both public packages hide wordWrapLine. Its direct internal tests import the pinned source on Pi and the checked-in Rust extension bundle with a test-only export on Rust.",
                "test-themes.ts uses chalk only for presentation. All assertions strip ANSI codes or supply their own borderColor, so the harness uses identity styling; it does not change any assertion.",
                "The test TUI is a two-method shim because Editor only touches tui.requestRender() and tui.terminal.rows. No production TUI class is reimplemented for this receipt.",
                "setTimeout/clearTimeout debounce is driven by a deterministic tick queue matching the two t.mock.timers calls in the upstream autocomplete cases.",
                "This receipt is separate from S7c1a0a9c6f.json, which records the native Rust editor replay for the same suite. CustomEditor still delegates ordinary editing keys to the native editor; a plain public Editor runs the JavaScript component.",
            ],
            "generated_cases": [],
        }
        path.write_text(json.dumps(report, indent=2) + "\n")
        print(f"wrote {path}")
    print(f"editor: {len(report_cases)} public cases, {len(custom_rows)} extra probes "
          f"verified on Pi and Rust")


if __name__ == "__main__":
    main()
