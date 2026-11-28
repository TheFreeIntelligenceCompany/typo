#!/usr/bin/env python3
"""Differential: `/settings` labels, current values, cycling, and persistence.

Each case starts from an identical seeded settings.json, opens `/settings`,
searches for one control, records the highlighted row, presses Enter, and reads
the persisted value. Both Pi 1.0.0 and the Rust port are driven through the same
PTY and use the same theme submenu navigation path.

Usage:
  python3 tests/reference/settings-selector-parity.py \
      --port "$CARGO_TARGET_DIR/debug/pi-port" \
      --pi /tmp/pi-v100-tag-current/packages/coding-agent/dist/bundle/cli.js
"""
import argparse
import json
import os
import re
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_cells import Pty, base_env  # noqa: E402

TEMP = tempfile.TemporaryDirectory(prefix="settings-parity-")
ROOT = Path(TEMP.name)

SEED = {
    "quietStartup": True,
    "theme": "system",
    "compaction": {"enabled": True},
    "terminal": {
        "showTerminalProgress": False,
        "showImages": True,
        "imageWidthCells": 60,
    },
    "images": {"autoResize": True, "blockImages": False},
    "enableSkillCommands": True,
    "editorPaddingX": 0,
    "outputPad": 1,
    "autocompleteMaxVisible": 5,
    "steeringMode": "one-at-a-time",
    "followUpMode": "one-at-a-time",
    "transport": "auto",
    "httpIdleTimeoutMs": 300000,
    "cacheWarming": "streaming",
    "hideThinkingBlock": False,
    "collapseChangelog": False,
    "enableInstallTelemetry": True,
    "defaultProjectTrust": "ask",
    "doubleEscapeAction": "tree",
    "treeFilterMode": "default",
    "tuiMode": "fullscreen",
    "fullscreenExitOutput": "transcript",
    "fullscreenScrollbar": "auto",
    "fullscreenCopyOnSelect": True,
    "fullscreenWheelScrollLines": "auto",
}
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

# label, search query, current value, value after Enter, persisted JSON path,
# persisted value after Enter, navigation keys after the selector row.
CASES = [
    ("Auto-compact", "auto-compact", "true", "false", ["compaction", "enabled"], False, b"\r"),
    ("Show images", "show images", "true", "false", ["terminal", "showImages"], False, b"\r"),
    ("Image width", "image width", "60", "80", ["terminal", "imageWidthCells"], 80, b"\r"),
    ("Auto-resize images", "auto-resize", "true", "false", ["images", "autoResize"], False, b"\r"),
    ("Block images", "block images", "false", "true", ["images", "blockImages"], True, b"\r"),
    ("Skill commands", "skill commands", "true", "false", ["enableSkillCommands"], False, b"\r"),
    ("Show hardware cursor", "hardware cursor", "false", "true", ["showHardwareCursor"], True, b"\r"),
    ("Editor padding", "editor padding", "0", "1", ["editorPaddingX"], 1, b"\r"),
    ("Output padding", "output padding", "1", "0", ["outputPad"], 0, b"\r"),
    ("Autocomplete max items", "autocomplete", "5", "7", ["autocompleteMaxVisible"], 7, b"\r"),
    ("Clear on shrink", "clear on shrink", "false", "true", ["terminal", "clearOnShrink"], True, b"\r"),
    ("Terminal progress", "terminal progress", "false", "true", ["terminal", "showTerminalProgress"], True, b"\r"),
    ("Steering mode", "steering mode", "one-at-a-time", "all", ["steeringMode"], "all", b"\r"),
    ("Follow-up mode", "follow-up mode", "one-at-a-time", "all", ["followUpMode"], "all", b"\r"),
    ("Transport", "transport", "auto", "sse", ["transport"], "sse", b"\r"),
    ("HTTP idle timeout", "http idle", "5 min", "disabled", ["httpIdleTimeoutMs"], 0, b"\r"),
    ("Cache warming", "cache warming", "streaming", "idle", ["cacheWarming"], "idle", b"\r"),
    ("Hide thinking", "hide thinking", "false", "true", ["hideThinkingBlock"], True, b"\r"),
    ("Collapse changelog", "collapse changelog", "false", "true", ["collapseChangelog"], True, b"\r"),
    ("Quiet startup", "quiet startup", "true", "header", ["quietStartup"], "header", b"\r"),
    ("Install telemetry", "install telemetry", "true", "false", ["enableInstallTelemetry"], False, b"\r"),
    ("Default project trust", "default project trust", "Ask", "Always trust", ["defaultProjectTrust"], "always", b"\r"),
    ("Double-escape action", "double-escape", "tree", "fork", ["doubleEscapeAction"], "fork", b"\r"),
    ("Tree filter mode", "tree filter", "default", "no-tools", ["treeFilterMode"], "no-tools", b"\r"),
    ("TUI mode", "tui mode", "fullscreen", "regular", ["tuiMode"], "regular", b"\r\x1b"),
    ("Fullscreen exit output", "fullscreen exit", "transcript", "resume-hint", ["fullscreenExitOutput"], "resume-hint", b"\r"),
    ("Fullscreen scrollbar", "fullscreen scrollbar", "auto", "always", ["fullscreenScrollbar"], "always", b"\r"),
    ("Fullscreen copy on select", "copy on select", "true", "false", ["fullscreenCopyOnSelect"], False, b"\r"),
    ("Fullscreen wheel scrolling", "wheel scrolling", "auto", "1", ["fullscreenWheelScrollLines"], 1, b"\r"),
]
THEME_NAV = {"pi": b"\r\x1b[B\x1b[B\r", "port": b"\r\x1b[B\x1b[B\r"}


def at(value, path):
    for key in path:
        if not isinstance(value, dict):
            return None
        value = value.get(key)
    return value


def setup(images=True):
    root = Path(tempfile.mkdtemp(dir=ROOT))
    (root / "settings.json").write_text(json.dumps(SEED, indent=2))
    (root / "models.json").write_text(json.dumps(MODELS))
    env = base_env(root)
    for key in ("ITERM_SESSION_ID", "KITTY_WINDOW_ID", "WEZTERM_PANE", "WT_SESSION",
                "GHOSTTY_RESOURCES_DIR", "WARP_SESSION_ID", "WARP_TERMINAL_SESSION_UUID",
                "PI_IMAGE_PROTOCOL"):
        env.pop(key, None)
    if images:
        env["KITTY_WINDOW_ID"] = "42"
    return root, env


def launch(exe, args, root, env, mode="fullscreen"):
    p = Pty(exe, [*args, "--offline", "--tui-mode", mode, "--model", "fake/a", "--no-session"], env, root, 110, 34)
    p.settle(0.5, 20)
    return p


def rows(p):
    return p.screen.snapshot()


def find_row(lines, label):
    pattern = re.compile(rf"^\s*[>→]\s+{re.escape(label)}\s{{2,}}(.*?)\s*$")
    for line in lines:
        match = pattern.match(line["text"])
        if match:
            return match.group(1)
    return None


def has_label(lines, label):
    return any(re.match(rf"^\s*[>→]?\s*{re.escape(label)}\s{{2,}}", line["text"]) for line in lines)


def read_json(root):
    data = json.loads((root / "settings.json").read_text())
    data.pop("lastChangelogVersion", None)
    return data


def run_case(binary, exe, args, case):
    label, query, current, changed, path, stored, nav = case
    root, env = setup()
    p = launch(exe, args, root, env)
    try:
        p.send(b"/settings\r")
        p.send(query.encode())
        before = find_row(rows(p), label)
        p.send(nav)
        after = find_row(rows(p), label)
        value = at(read_json(root), path)
        return {"before": before, "after": after, "stored": value, "current": current, "changed": changed, "expected": stored}
    finally:
        p.close()


def run_theme(binary, exe, args):
    root, env = setup()
    p = launch(exe, args, root, env)
    try:
        p.send(b"/settings\r")
        p.send(b"theme")
        before = find_row(rows(p), "Theme")
        p.send(THEME_NAV[binary])
        after = find_row(rows(p), "Theme")
        return {"before": before, "after": after, "stored": at(read_json(root), ["theme"]), "current": "system", "changed": "dark", "expected": "dark"}
    finally:
        p.close()


IMAGE_CASES = [
    ("kitty fullscreen", "fullscreen", {"KITTY_WINDOW_ID": "42"}, None, True),
    ("iterm fullscreen", "fullscreen", {"ITERM_SESSION_ID": "fixture"}, None, False),
    ("iterm regular", "regular", {"ITERM_SESSION_ID": "fixture"}, None, True),
    ("plain terminal", "regular", {}, None, False),
    ("tmux around kitty", "regular", {"TERM": "tmux-256color", "KITTY_WINDOW_ID": "42"}, None, False),
    ("protocol override in tmux", "fullscreen", {"TERM": "tmux-256color", "PI_IMAGE_PROTOCOL": "KITTY"}, None, True),
    ("settings disable kitty", "regular", {"KITTY_WINDOW_ID": "42"}, False, False),
    ("settings override disabled env", "fullscreen", {"PI_IMAGE_PROTOCOL": "none"}, "kitty", True),
    ("settings choose iterm fullscreen", "fullscreen", {"KITTY_WINDOW_ID": "42"}, "iterm2", False),
]


def check_images(exe, args, mode, hints, setting, supported):
    root, env = setup(images=False)
    env.update(hints)
    if setting is not None:
        settings = read_json(root)
        settings.setdefault("terminal", {})["images"] = setting
        (root / "settings.json").write_text(json.dumps(settings))
    p = launch(exe, args, root, env, mode)
    try:
        p.send(b"/settings\r")
        p.send(b"image")
        lines = rows(p)
        result = {
            "show": has_label(lines, "Show images"),
            "width": has_label(lines, "Image width"),
            "resize": has_label(lines, "Auto-resize images"),
            "block": has_label(lines, "Block images"),
        }
        expected = {"show": supported, "width": supported, "resize": True, "block": True}
        return result, expected
    finally:
        p.close()


def launch_restart(exe, args, root, env):
    p = Pty(exe, [*args, "--offline", "--model", "fake/a", "--no-session"], env, root, 110, 34)
    p.settle(0.5, 20)
    return p


def seeded_root(**overrides):
    root, env = setup()
    data = json.loads((root / "settings.json").read_text())
    data.update(overrides)
    (root / "settings.json").write_text(json.dumps(data, indent=2))
    return root, env


def restart_checks(binary, exe, args):
    """Verify a fresh process applies persisted values; no --tui-mode flag."""
    checks = []
    banner = "pi-port" if binary == "port" else "v1.0.0"
    for quiet, shown in [(True, False), ("header", True), (False, True)]:
        root, env = seeded_root(quietStartup=quiet, tuiMode="fullscreen")
        p = launch_restart(exe, args, root, env)
        try:
            visible = any(banner in line["text"] for line in rows(p))
            checks.append((f"quietStartup={quiet!r} startup banner", visible == shown, {"visible": visible, "expected": shown}))
        finally:
            p.close()
    for mode, alternate in [("regular", False), ("fullscreen", True)]:
        root, env = seeded_root(tuiMode=mode)
        p = launch_restart(exe, args, root, env)
        try:
            checks.append((f"tuiMode={mode} alternate screen", p.screen.alt == alternate, {"alt": p.screen.alt, "expected": alternate}))
        finally:
            p.close()
    for project, expected in [(None, "Always trust"), ("never", "Always trust")]:
        root, env = seeded_root(defaultProjectTrust="always")
        if project is not None:
            project_dir = root / ".pi"
            project_dir.mkdir()
            (project_dir / "settings.json").write_text(json.dumps({"defaultProjectTrust": project}))
        p = launch_restart(exe, args, root, env)
        try:
            p.send(b"/settings\r")
            p.send(b"default project trust")
            got = find_row(rows(p), "Default project trust")
            label = "defaultProjectTrust restart"
            if project is not None:
                label += " ignores project override"
            checks.append((label, got == expected, {"row": got, "expected": expected}))
        finally:
            p.close()
    return checks


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", default=os.environ.get("PI_PORT_BIN", ""))
    parser.add_argument("--pi", default="/tmp/pi-v100-darwin-reference/pi/pi")
    parser.add_argument("--only", default="")
    options = parser.parse_args()
    if not options.port:
        parser.error("--port is required (path to target/debug/pi-port)")
    binaries = {
        "port": (options.port, []),
        "pi": ("node", [options.pi]) if options.pi.endswith(".js") else (options.pi, []),
    }
    failures = []
    records = {}
    for name, (exe, args) in binaries.items():
        records[name] = {}
        for case in CASES:
            if options.only and options.only.lower() not in case[0].lower():
                continue
            result = run_case(name, exe, args, case)
            records[name][case[0]] = result
            ok = result["before"] == case[2] and result["stored"] == case[5]
            if case[0] != "TUI mode":
                ok = ok and result["after"] == case[3]
            if not ok:
                failures.append((name, case[0], result))
            print(f"{name:4} {case[0]:28} {str(result['before']):16} -> {str(result['after']):16} json={result['stored']!r} {'ok' if ok else 'FAIL'}")
        if not options.only:
            result = run_theme(name, exe, args)
            records[name]["Theme"] = result
            ok = result["before"] == "system" and result["after"] == "dark" and result["stored"] == "dark"
            if not ok:
                failures.append((name, "Theme", result))
            print(f"{name:4} {'Theme':28} {str(result['before']):16} -> {str(result['after']):16} json={result['stored']!r} {'ok' if ok else 'FAIL'}")
            for label, mode, hints, setting, supported in IMAGE_CASES:
                got, expected = check_images(exe, args, mode, hints, setting, supported)
                ok = got == expected
                if not ok:
                    failures.append((name, label, got))
                print(f"{name:4} {label:32} {got} {'ok' if ok else 'FAIL'}")
            for check, ok, detail in restart_checks(name, exe, args):
                if not ok:
                    failures.append((name, check, detail))
                print(f"{name:4} restart {check:48} {'ok' if ok else 'FAIL'}")

    for case in CASES:
        label = case[0]
        if options.only and options.only.lower() not in label.lower():
            continue
        a = records["port"].get(label)
        b = records["pi"].get(label)
        after_a = None if label == "TUI mode" else a["after"] if a else None
        after_b = None if label == "TUI mode" else b["after"] if b else None
        if a and b and (a["before"], after_a, a["stored"]) != (b["before"], after_b, b["stored"]):
            failures.append(("diff", label, {"port": a, "pi": b}))
    if not options.only:
        a, b = records["port"]["Theme"], records["pi"]["Theme"]
        if (a["before"], a["after"], a["stored"]) != (b["before"], b["after"], b["stored"]):
            failures.append(("diff", "Theme", {"port": a, "pi": b}))

    print()
    if failures:
        print(f"{len(failures)} FAILURE(S)")
        for failure in failures:
            print(json.dumps(failure, indent=2, default=str))
        return 1
    print(f"settings selector parity: {len(records['port'])} cases match Pi 1.0.0")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
