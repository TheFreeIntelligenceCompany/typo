#!/usr/bin/env python3
"""Differential: theme submenu, live preview, automatic pairs, and cancel.

Both binaries get the same custom themes. The custom accents are distinct so
the highlighted row proves that moving in the menu previews the theme before
the setting is saved. Automatic mode is exercised end to end: nested light and
dark selection, Apply, restart, Cancel, and Change mode.

Usage:
  python3 tests/reference/theme-automatic-parity.py \
      --port "$CARGO_TARGET_DIR/debug/pi-port" \
      --pi /tmp/pi-v100-darwin-reference/pi/pi
"""
import argparse
import json
import os
import re
import shutil
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_cells import Pty, base_env  # noqa: E402

REPO = Path(__file__).resolve().parents[2]
DARK_THEME = json.loads((REPO / "assets/themes/dark.json").read_text())
ACCENTS = {"alpha": "#445566", "zebra": "#112233"}
MODELS = {
    "providers": {
        "fake": {
            "api": "openai-completions",
            "apiKey": "x",
            "baseUrl": "http://127.0.0.1:1/v1",
            "models": [{"id": "a"}],
        }
    }
}


def setup(theme="system"):
    root = Path(tempfile.mkdtemp(prefix="theme-automatic-"))
    (root / "settings.json").write_text(json.dumps({"quietStartup": True, "theme": theme}, indent=2))
    (root / "models.json").write_text(json.dumps(MODELS))
    themes = root / "themes"
    themes.mkdir()
    for name, accent in ACCENTS.items():
        document = json.loads(json.dumps(DARK_THEME))
        document["name"] = name
        document["colors"]["accent"] = accent
        (themes / f"{name}.json").write_text(json.dumps(document))
    env = base_env(root)
    env["ITERM_SESSION_ID"] = "parity"
    return root, env


class BackgroundFallbackPty(Pty):
    def respond(self, data):
        # Exercise COLORFGBG on terminals that do not answer background queries.
        super().respond(data.replace(b"\x1b]11;?", b""))


def launch(exe, args, root, env):
    p = BackgroundFallbackPty(exe, [*args, "--offline", "--tui-mode", "fullscreen", "--model", "fake/a", "--no-session"], env, root, 110, 34)
    p.settle(0.5, 20)
    return p


def line_with(lines, needle):
    for line in lines:
        if needle in line["text"]:
            return line
    return None


def fg_at(line, needle):
    if line is None:
        return None
    index = line["text"].index(needle)
    for run in line["runs"]:
        if run["start"] <= index < run["end"]:
            return run["fg"]
    return None


def selected(lines, label):
    for line in lines:
        if re.match(rf"^\s*[→>]\s+.*\b{re.escape(label)}\b", line["text"]):
            return line
    return None


def settings_row(p, label="Theme"):
    for line in p.screen.snapshot():
        match = re.match(rf"^\s*[>→]\s+{re.escape(label)}\s{{2,}}(.*?)\s*$", line["text"])
        if match:
            return match.group(1)
    return None


def stored(root):
    return json.loads((root / "settings.json").read_text()).get("theme")


def run(exe, args):
    root, env = setup()
    env["COLORFGBG"] = "15;0"
    p = launch(exe, args, root, env)
    checks = []

    def check(name, got, expected):
        checks.append((name, got == expected, {"got": got, "expected": expected}))

    try:
        p.send(b"/settings\r")
        p.send(b"theme")
        p.send(b"\r")
        lines = p.screen.snapshot()
        check("single initial row", selected(lines, "system")["text"].rstrip(), "→ ✓ system     Theme created from your terminal's colors")

        p.send(b"\x1b[B\x1b[B")
        lines = p.screen.snapshot()
        check("alpha preview row", fg_at(selected(lines, "alpha"), "alpha"), ("rgb", 68, 85, 102))
        check("alpha preview not saved", stored(root), "system")

        p.send(b"\x1b[A\x1b[A\x1b[A")
        lines = p.screen.snapshot()
        check("zebra preview row", fg_at(selected(lines, "zebra"), "zebra"), ("rgb", 17, 34, 51))

        p.send(b"\x1b")
        check("cancel restores row", settings_row(p), "system")
        check("cancel keeps setting", stored(root), "system")

        # Stage both halves of an automatic pair, then cancel.
        p.send(b"\r")
        p.send(b"\x1b[B\r")
        check("automatic defaults light", line_with(p.screen.snapshot(), "Light theme")["text"].rstrip(), "→ Light theme  system")
        check("automatic defaults dark", line_with(p.screen.snapshot(), "Dark theme")["text"].rstrip(), "  Dark theme   system")
        p.send(b"\r")
        p.send(b"\x1b[B\r")
        p.send(b"\x1b[B\r")
        p.send(b"\x1b[B\r")
        check("automatic staged light", line_with(p.screen.snapshot(), "Light theme")["text"].rstrip(), "  Light theme  alpha")
        check("automatic staged dark", line_with(p.screen.snapshot(), "Dark theme")["text"].rstrip(), "→ Dark theme   alpha")
        p.send(b"\x1b")
        check("automatic cancel keeps setting", stored(root), "system")
        check("automatic cancel restores row", settings_row(p), "system")

        # Select two different themes and apply the pair.
        p.send(b"\r")
        p.send(b"\x1b[B\r")
        p.send(b"\r")
        p.send(b"\x1b[B\r")
        p.send(b"\x1b[B\r")
        p.send(b"\x1b[A\r")
        p.send(b"\x1b[B\r")
        check("automatic apply row", settings_row(p), "alpha/zebra")
        check("automatic apply json", stored(root), "alpha/zebra")
    finally:
        p.close()

    for background, expected in [("15;0", "zebra"), ("0;15", "alpha")]:
        settings = json.loads((root / "settings.json").read_text())
        settings["theme"] = "alpha/zebra"
        (root / "settings.json").write_text(json.dumps(settings))
        p = launch(exe, args, root, {**env, "COLORFGBG": background})
        try:
            p.send(b"/settings\r")
            p.send(b"theme")
            check(f"restart under {background}", settings_row(p), "alpha/zebra")
            p.send(b"\r")
            p.send(b"\x1b[A\r")
            p.send(b"\r")
            check(f"active single under {background}", stored(root), expected)
            check(f"selected row under {background}", settings_row(p), expected)
        finally:
            p.close()

    # More than ten themes exercises the visible window and its position indicator.
    settings = json.loads((root / "settings.json").read_text())
    settings["theme"] = "alpha"
    (root / "settings.json").write_text(json.dumps(settings))
    for n in range(12):
        theme = {**DARK_THEME, "name": f"extra{n:02}"}
        (root / "themes" / f"extra{n:02}.json").write_text(json.dumps(theme))
    p = launch(exe, args, root, env)
    try:
        p.send(b"/settings\r")
        p.send(b"theme")
        p.send(b"\r")
        p.send(b"\x1b[A" * 3)
        lines = p.screen.snapshot()
        check("long list wraps to last", selected(lines, "zebra") is not None, True)
        check("long list position", line_with(lines, "(18/18)") is not None, True)
        check("long list first row offscreen", line_with(lines, "✓ alpha") is None, True)
        p.send(b"\x1b[B")
        lines = p.screen.snapshot()
        check("long list wraps to first", selected(lines, "system") is not None, True)
        check("long list position after wrap", line_with(lines, "(1/18)") is not None, True)
    finally:
        p.close()
    shutil.rmtree(root)
    return checks


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", default=os.environ.get("PI_PORT_BIN", ""))
    parser.add_argument("--pi", default="/tmp/pi-v100-darwin-reference/pi/pi")
    options = parser.parse_args()
    if not options.port:
        parser.error("--port is required (path to target/debug/pi-port)")
    binaries = {
        "port": (options.port, []),
        "pi": ("node", [options.pi]) if options.pi.endswith(".js") else (options.pi, []),
    }
    records = {}
    failures = []
    for name, (exe, args) in binaries.items():
        checks = run(exe, args)
        records[name] = checks
        for label, ok, detail in checks:
            if not ok:
                failures.append((name, label, detail))
            print(f"{name:4} {label:36} {'ok' if ok else 'FAIL'} {detail if not ok else ''}")

    for label, port_ok, port_detail in records["port"]:
        pi_ok = next(ok for name, ok, _ in records["pi"] if name == label)
        if port_ok != pi_ok:
            failures.append(("diff", label, {"port": port_ok, "pi": pi_ok}))
    if failures:
        print(f"\n{len(failures)} FAILURE(S)")
        for failure in failures:
            print(json.dumps(failure, default=str))
        return 1
    print(f"\ntheme automatic parity: {len(records['port'])} checks match Pi")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
