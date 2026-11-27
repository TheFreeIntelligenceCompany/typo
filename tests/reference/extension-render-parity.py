#!/usr/bin/env python3
"""Deterministic PTY differential for extension-owned TUI rendering.

Usage: python3 tests/reference/extension-render-parity.py /path/to/pi /path/to/pi-port

Compares Pi 1.0.0 with the Rust port on custom headers/footers, widgets,
statuses, custom entries/messages, tool renderers, visible width, truncation,
Text wrapping, Box backgrounds, themes, fullscreen scroll, expansion, and
resize. The comparison is cell-based: row text plus canonical SGR runs.

The core editor layout is intentionally not compared: Pi pins a boxed editor
and footer to the bottom of a fullscreen viewport, while the Rust port's
regular mode uses an inline prompt and its fullscreen mode falls back to an
inline transcript when the transcript fits. Those differences are documented
in docs/upstream-tui-extension-parity.md. This script locates extension-owned
marker rows by content and compares their cells, so a core row offset does not
hide an extension rendering difference.

Evidence class: TRUE-PTY. Requires pty.openpty() and a local terminal-query
emulator; no provider, network, or credentials are used.
"""
import json
import os
import sys
import tempfile
import time
from pathlib import Path

# Set PARITY_COLOR=256 to exercise the indexed-color fallback instead of
# truecolor. Both binaries still receive the same TERM/COLORTERM/PI_TRUE_COLOR.
COLOR_ENV = (
    {"COLORTERM": "", "PI_TRUE_COLOR": "0"}
    if os.environ.get("PARITY_COLOR") == "256"
    else None
)

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_cells import Pty, base_env  # noqa: E402

CHROME = r"""
import {Text, Box, truncateToWidth, visibleWidth} from "@earendil-works/pi-tui";

const lines = [
  "Static above widget",
  "CJK 汉字 width",
  "Emoji 🇨🇳 and e\u0301",
  "Tab\there",
  "Long " + "abcdefghij".repeat(7),
  ...Array.from({length: 8}, (_, i) => "List row " + i),
];

export default pi => {
  pi.on("session_start", (_event, ctx) => {
    ctx.ui.setHeader((tui, theme) => ({
      render(width) {
        return [
          "HDR|w=" + width + "|" + theme.fg("accent", "accent") + "|" + theme.bold("bold") + "|" + theme.bg("customMessageBg", "bg") + "|end",
          "HDR2|" + theme.fg("muted", "汉字") + "|e\u0301|🇨🇳|\t|" + "H".repeat(Math.max(0, width - 20)),
        ];
      },
      invalidate() {},
      dispose() {},
    }));
    ctx.ui.setWidget("above", lines, {placement: "aboveEditor"});
    ctx.ui.setWidget("below", (tui, theme) => ({
      render(width) { return ["WGT-BELOW|w=" + width + "|" + theme.bold("bold") + "|" + theme.fg("accent", "accent")]; },
      invalidate() {},
      dispose() {},
    }), {placement: "belowEditor"});
    ctx.ui.setStatus("z", "Second status");
    ctx.ui.setStatus("a", "  First  status ");
    ctx.ui.setFooter((tui, theme, data) => ({
      render(width) {
        const statuses = data.getExtensionStatuses();
        return [
          "FTR|w=" + width + "|" + [...statuses].sort(([a], [b]) => a.localeCompare(b)).map(([k, v]) => k + "=" + v).join(","),
          "FTR2|" + theme.bold("Status") + "|" + theme.fg("accent", "ok") + "|" + "F".repeat(Math.max(0, width - 18)),
        ];
      },
      dispose() {},
    }));
  });

  pi.registerCommand("diag", {
    description: "Component diagnostics",
    handler: async (_args, ctx) => {
      const theme = ctx.ui.theme;
      const text = new Text("alpha beta gamma delta epsilon", 1, 0);
      const box = new Box(1, 0, text => theme.bg("customMessageBg", text));
      box.addChild(new Text("boxed text", 0, 0));
      const payload = {
        text: [
          "W=" + JSON.stringify({tab: visibleWidth("a\tb"), cjk: visibleWidth("汉汉"), emoji: visibleWidth("🇨🇳x"), ansi: visibleWidth("\x1b[31mred\x1b[0m")}),
          "W2=" + JSON.stringify({comb: visibleWidth("e\u0301"), flags: visibleWidth("🇨🇳"), tabOnly: visibleWidth("\t")}),
          "T=" + JSON.stringify({five: truncateToWidth("abcdefghij", 5), cjk: truncateToWidth("汉汉汉", 4), pad: truncateToWidth("abc", 5, "...", true), dot: truncateToWidth("abcdefghij", 5, "…")}),
          "T2=" + JSON.stringify({zero: truncateToWidth("abc", 0), empty: truncateToWidth("", 5), emptyPad: truncateToWidth("", 5, "...", true), noEllipsis: truncateToWidth("abcdefghij", 5, ""), ansi: truncateToWidth("\x1b[31mabcdefghij\x1b[0m", 5), tab: truncateToWidth("a\tb", 3), comb: truncateToWidth("e\u0301e\u0301", 2)}),
          "TX=" + JSON.stringify(text.render(12)),
          "TX2=" + JSON.stringify([new Text("   ", 1, 0).render(8), new Text("a\tb", 1, 0).render(4), new Text("one two three four", 2, 0).render(10)]),
          "BOX=" + JSON.stringify(box.render(16)),
        ].join("\n"),
      };
      pi.appendEntry("diag", payload);
    },
  });

  pi.registerCommand("add", {
    description: "Append custom entry and message",
    handler: async (_args, ctx) => {
      pi.appendEntry("probe-entry", {index: 7});
      await pi.sendMessage({customType: "probe-msg", content: "probe message body", display: true, details: {index: 3}}, {triggerTurn: false});
    },
  });

  pi.registerCommand("bad", {
    description: "Append an entry whose renderer throws",
    handler: () => pi.appendEntry("bad-entry", {index: 9}),
  });
  pi.registerCommand("badmsg", {
    description: "Append a message whose renderer throws",
    handler: async () => pi.sendMessage({customType: "bad-msg", content: "bad message body", display: true, details: {index: 9}}, {triggerTurn: false}),
  });

  pi.registerCommand("light", {description: "Switch light theme", handler: (_args, ctx) => ctx.ui.setTheme("light")});
  pi.registerCommand("dark", {description: "Switch dark theme", handler: (_args, ctx) => ctx.ui.setTheme("dark")});
  pi.registerCommand("long", {
    description: "Replace the above widget with one long line",
    handler: (_args, ctx) => ctx.ui.setWidget("above", ["LongWidget " + "abcdefghij".repeat(12)], {placement: "aboveEditor"}),
  });

  pi.registerEntryRenderer("probe-entry", (entry, options) => new Text("ENTRY|index=" + entry.data.index + "|expanded=" + options.expanded, 0, 0));
  pi.registerEntryRenderer("diag", entry => new Text(entry.data.text, 0, 0));
  pi.registerEntryRenderer("bad-entry", () => { throw new Error("entry renderer failed"); });
  pi.registerMessageRenderer("probe-msg", (message, options, theme) =>
    new Text("MESSAGE|index=" + message.details.index + "|pad=" + options.outputPad + "|expanded=" + options.expanded + "|" + theme.fg("accent", message.content), 0, 0));
  pi.registerMessageRenderer("bad-msg", () => { throw new Error("message renderer failed"); });
};
"""

REPLAY = r"""
import {Text} from "@earendil-works/pi-tui";
export default pi => {
  pi.registerTool({
    name: "render_tool", label: "Render Tool", description: "parity tool",
    parameters: {type: "object", properties: {label: {type: "string"}}},
    execute: async () => ({content: [{type: "text", text: "unused"}]}),
    renderCall(args, theme) {
      return new Text("TOOLCALL|label=" + args.label + "|" + theme.fg("accent", "accent"), 0, 0);
    },
    renderResult(result, options, theme) {
      const body = result.content?.[0]?.text ?? "";
      return new Text("TOOLRESULT|" + (options.isPartial ? "partial" : "final") + "|" + body + "|" + theme.bold("bold"), 0, 0);
    },
  });
  pi.registerMessageRenderer("replay-msg", (message, options, theme) =>
    new Text("MSG|" + message.details.index + "|pad=" + options.outputPad + "|expanded=" + options.expanded + "|" + theme.fg("accent", message.content), 0, 0));
  pi.registerEntryRenderer("replay-entry", (entry, options) =>
    new Text("ENTRY|" + entry.data.index + "|expanded=" + options.expanded, 0, 0));
  pi.registerEntryRenderer("replay-broken", () => { throw new Error("entry renderer failed"); });
  pi.registerMessageRenderer("replay-broken-msg", () => { throw new Error("message renderer failed"); });
};
"""

CHROME_MARKERS = (
    "HDR|", "HDR2|", "Static above widget", "CJK 汉字 width", "Emoji 🇨🇳",
    "Tab\there", "Long ", "List row ", "... (widget truncated)",
    "WGT-BELOW|", "FTR|", "FTR2|", "W=", "W2=", "T=", "T2=", "TX=", "TX2=",
    "BOX=", "ENTRY|index=7", "MESSAGE|index=3", "[bad-entry]", "[bad-msg]",
    " bad message body", "LongWidget",
)
REPLAY_MARKERS = (
    "TOOLCALL|", "TOOLRESULT|", "MSG|4|", "ENTRY|5|", "[replay-broken]",
    "[replay-broken-msg]", " BROKEN MESSAGE",
)


def marker_key(text, markers):
    stripped = text.lstrip(" ")
    for marker in markers:
        if text.startswith(marker) or stripped.startswith(marker):
            return marker
    return None


def collect(pty, markers, into):
    for row in pty.screen.all_rows():
        key = marker_key(row["text"], markers)
        if key is not None:
            into[key] = row
    return into


def run_key(run):
    return (run["start"], run["end"], tuple(run["fg"]), tuple(run["bg"]),
            tuple(sorted(run["attrs"])))


def collect_set(pty, markers, into):
    # Only the visible snapshot of each checkpoint. Scrollback retains superseded
    # frames (old widths and pre-theme colors), which are not current behavior.
    for row in pty.screen.snapshot():
        key = marker_key(row["text"], markers)
        if key is not None:
            text = row["text"]
            runs = []
            for run in row["runs"]:
                if run["start"] >= len(text):
                    continue
                runs.append(run_key({**run, "end": min(run["end"], len(text))}))
            into.setdefault(key, set()).add((text, tuple(runs)))


def prepare(root):
    (root / "settings.json").write_text(json.dumps({
        "quietStartup": True,
        "enabledModels": ["fake/a"],
    }))
    (root / "models.json").write_text(json.dumps({
        "providers": {"fake": {
            "api": "openai-completions",
            "apiKey": "fixture",
            "baseUrl": "http://127.0.0.1:1/v1",
            "models": [{"id": "a"}],
        }},
    }))


def start(exe, root, extension, args=(), mode="regular", width=80, height=24, session=None):
    prepare(root)
    command = [exe, "--offline", "--tui-mode", mode, "--use-theme", "dark",
               "--model", "fake/a", "-e", str(extension)]
    if session is None:
        command.append("--no-session")
    else:
        command.extend(["--session", str(session)])
    command.extend(args)
    proc = Pty(exe, command[1:], base_env(root, COLOR_ENV), root, width, height)
    if not proc.settle(0.5, 20):
        raise AssertionError(f"{exe} did not settle: {bytes(proc.raw[-800:])!r}")
    return proc


def snapshot(proc, markers, into):
    collect_set(proc, markers, into)


def send(proc, keys, settle=0.35):
    proc.send(keys)
    time.sleep(settle)
    proc.settle(0.35, 6)


def chrome_run(exe, root, mode):
    ext = root / "chrome.mjs"
    ext.write_text(CHROME)
    proc = None
    evidence = {}
    try:
        proc = start(exe, root, ext, mode=mode, width=100, height=32)
        snapshot(proc, CHROME_MARKERS, evidence)
        for command, label in ((b"/diag\r", "diag"), (b"/add\r", "add"),
                               (b"/bad\r", "bad-entry"), (b"/badmsg\r", "bad-msg")):
            send(proc, command)
            snapshot(proc, CHROME_MARKERS, evidence)
        send(proc, b"/light\r")
        snapshot(proc, CHROME_MARKERS, evidence)
        send(proc, b"/long\r")
        send(proc, b"/diag\r")
        snapshot(proc, CHROME_MARKERS, evidence)
        proc.resize(50, 18)
        time.sleep(0.4)
        proc.settle(0.4, 8)
        snapshot(proc, CHROME_MARKERS, evidence)
        return evidence
    finally:
        if proc is not None:
            proc.close()


def session_rows(root):
    stamp = "2026-01-01T00:00:00.000Z"
    rows = [{
        "type": "session", "version": 3, "id": "extension-render-parity",
        "cwd": str(root.resolve()), "timestamp": stamp,
    }]
    parent = None
    tick = 1

    def message(entry_id, payload):
        nonlocal parent, tick
        rows.append({
            "type": "message", "id": entry_id, "parentId": parent,
            "timestamp": stamp, "message": payload,
        })
        parent = entry_id
        tick += 1

    def assistant(content, stop="stop"):
        return {
            "role": "assistant", "content": content,
            "api": "openai-completions", "provider": "fake", "model": "a",
            "usage": {"input": 1, "output": 1, "cacheRead": 0, "cacheWrite": 0,
                      "totalTokens": 2,
                      "cost": {"input": 0, "output": 0, "cacheRead": 0,
                               "cacheWrite": 0, "total": 0}},
            "stopReason": stop, "timestamp": tick,
        }

    for index in range(1, 21):
        message(f"u{index}", {
            "role": "user", "content": [{
                "type": "text", "text": f"history user {index} " * 4,
            }], "timestamp": tick,
        })
        message(f"a{index}", assistant([{
            "type": "text", "text": f"history assistant {index} " * 5,
        }]))
    message("tc1", assistant([{
        "type": "toolCall", "id": "call-1", "name": "render_tool",
        "arguments": {"label": "alpha"},
    }], "toolUse"))
    message("tr1", {
        "role": "toolResult", "toolCallId": "call-1", "toolName": "render_tool",
        "content": [{"type": "text", "text": "RESULT alpha"}],
        "details": {"ok": True}, "isError": False, "timestamp": tick,
    })
    message("after", assistant([{"type": "text", "text": " after tool " * 5}]))
    message("cm1", {
        "role": "custom", "customType": "replay-msg",
        "content": "CUSTOM MESSAGE", "display": True,
        "details": {"index": 4}, "timestamp": tick,
    })
    message("hidden", {
        "role": "custom", "customType": "replay-msg",
        "content": "HIDDEN MESSAGE", "display": False,
        "details": {"index": 99}, "timestamp": tick,
    })
    message("tail-u", {"role": "user", "content": [{
        "type": "text", "text": "tail user",
    }], "timestamp": tick})
    message("tail-a", assistant([{"type": "text", "text": "tail assistant"}]))
    rows.append({
        "type": "custom", "customType": "replay-entry", "data": {"index": 5},
        "id": "ce1", "parentId": parent, "timestamp": stamp,
    })
    rows.append({
        "type": "custom", "customType": "replay-broken", "data": {"index": 6},
        "id": "ce2", "parentId": "ce1", "timestamp": stamp,
    })
    rows.append({
        "type": "message", "id": "cm2", "parentId": "ce2", "timestamp": stamp,
        "message": {
            "role": "custom", "customType": "replay-broken-msg",
            "content": "BROKEN MESSAGE", "display": True,
            "details": {"index": 7}, "timestamp": tick,
        },
    })
    return rows


def replay_run(exe, root):
    ext = root / "replay.mjs"
    ext.write_text(REPLAY)
    sessions = root / "sessions" / "parity"
    sessions.mkdir(parents=True, exist_ok=True)
    path = sessions / "replay.jsonl"
    path.write_text("".join(json.dumps(row) + "\n" for row in session_rows(root)))
    proc = None
    evidence = {}
    try:
        proc = start(exe, root, ext, mode="fullscreen", session=path)
        collect_set(proc, REPLAY_MARKERS, evidence)
        send(proc, b"\x1b[5~")  # page up: reveal tool renderers and custom message
        collect_set(proc, REPLAY_MARKERS, evidence)
        send(proc, b"\x0f")  # Ctrl+O: expand tool output
        collect_set(proc, REPLAY_MARKERS, evidence)
        send(proc, b"\x1b[5~")
        collect_set(proc, REPLAY_MARKERS, evidence)
        send(proc, b"\x1b[6~")
        collect_set(proc, REPLAY_MARKERS, evidence)
        proc.resize(60, 20)
        time.sleep(0.4)
        proc.settle(0.4, 8)
        collect_set(proc, REPLAY_MARKERS, evidence)
        send(proc, b"\x1b[H")
        collect_set(proc, REPLAY_MARKERS, evidence)
        send(proc, b"\x1b[F")
        collect_set(proc, REPLAY_MARKERS, evidence)
        hidden = any("HIDDEN MESSAGE" in row["text"] for row in proc.screen.all_rows())
        return evidence, hidden
    finally:
        if proc is not None:
            proc.close()


def compare(label, pi, rust, failures):
    keys = sorted(set(pi) | set(rust))
    for key in keys:
        if key not in pi or key not in rust:
            failures.append(f"{label}: marker {key!r} missing on one side")
            print(f"[{label}] MISSING {key!r} pi={key in pi} rust={key in rust}")
            continue
        if pi[key] != rust[key]:
            failures.append(f"{label}: marker {key!r} differs")
            print(f"[{label}] MISMATCH {key!r}")
            print(f"  pi   text={pi[key]['text']!r}")
            print(f"       runs={pi[key]['runs']!r}")
            print(f"  rust text={rust[key]['text']!r}")
            print(f"       runs={rust[key]['runs']!r}")
        else:
            print(f"[{label}] OK {key!r}")


def compare_sets(label, pi, rust, failures):
    keys = sorted(set(pi) | set(rust))
    for key in keys:
        left, right = pi.get(key, set()), rust.get(key, set())
        if left == right:
            print(f"[{label}] OK {key!r} ({len(left)} variant(s))")
            continue
        failures.append(f"{label}: marker set {key!r} differs")
        print(f"[{label}] MISMATCH {key!r}")
        for name, values in (("pi", left), ("rust", right)):
            for text, runs in sorted(values):
                print(f"  {name} text={text!r}")
                print(f"       runs={runs!r}")


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    pi, rust = map(os.path.abspath, sys.argv[1:])
    failures = []
    for mode in ("regular", "fullscreen"):
        results = {}
        for name, exe in (("pi", pi), ("rust", rust)):
            with tempfile.TemporaryDirectory(prefix="extension-render-parity-") as tmp:
                try:
                    results[name] = chrome_run(exe, Path(tmp), mode)
                except Exception as error:
                    failures.append(f"chrome/{mode}/{name}: {error}")
                    print(f"[chrome/{mode}/{name}] RUN FAILED {error}")
        if "pi" in results and "rust" in results:
            compare_sets(f"chrome/{mode}", results["pi"], results["rust"], failures)

    replay_results = {}
    for name, exe in (("pi", pi), ("rust", rust)):
        with tempfile.TemporaryDirectory(prefix="extension-render-parity-") as tmp:
            try:
                replay_results[name] = replay_run(exe, Path(tmp))
            except Exception as error:
                failures.append(f"replay/{name}: {error}")
                print(f"[replay/{name}] RUN FAILED {error}")
    if "pi" in replay_results and "rust" in replay_results:
        compare_sets("replay", replay_results["pi"][0], replay_results["rust"][0], failures)
        for name, (_evidence, hidden) in replay_results.items():
            print(f"[replay/{name}] {'OK' if not hidden else 'MISMATCH'} hidden custom message omitted")
            if hidden:
                failures.append(f"replay/{name}: display=false custom message was rendered")

    if failures:
        print("\nFAILURES:")
        for failure in failures:
            print(f"- {failure}")
        sys.exit(1)
    print("\nAll extension-owned rendering markers match.")


if __name__ == "__main__":
    main()
