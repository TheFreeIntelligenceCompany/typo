"""Choose, reopen and cancel saved sessions using an actual terminal."""
import re
from pty_helpers import drain_wait

import fcntl
import struct
import json
import os
import pathlib
import pty
import select
import subprocess
import sys
import tempfile
import termios
import time


# The developer's own credentials and settings must not reach this fixture.
# `TYPO_AGENT_DIR` outranks the `PI_CODING_AGENT_DIR` set below (`resources::agent_dir`) and
# `TYPO_OFFLINE` is honoured beside `PI_OFFLINE` (`resources::offline`), so both are dropped
# rather than pinned. Names are matched by shape, not listed: thirty key-shaped variables
# exist today. Tracked in #140.
def _inherited():
    return {k: v for k, v in os.environ.items()
            if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                "_CREDENTIALS", "_BASE_URL"))
                    or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                     "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                    or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))}

with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp).resolve()
    sessions = root / "sessions"
    sessions.mkdir()
    for name, cwd in (("Atlas", root), ("Zephyr Ω", root / "elsewhere")):
        entries = [
            dict(type="session", version=3, id=name, cwd=str(cwd), timestamp="2026-01-01T00:00:00Z"),
            dict(type="message", id="a", parentId=None, message=dict(role="user", content="history of " + name)),
            dict(type="session_info", id="b", parentId="a", name=name),
        ]
        (sessions / (name + ".jsonl")).write_text("".join(json.dumps(e) + "\n" for e in entries))

    disposable = sessions / "disposable.jsonl"
    disposable.write_text((sessions / "Atlas.jsonl").read_text().replace("Atlas", "Remove me"))
    trash = root / "trash"
    trash.write_text('#!/bin/sh\ncase "$1" in */disposable.jsonl) exit 1;; esac\n[ -f "$1" ] || exit 1\n/bin/mv "$1" "$1.trashed"\n')
    trash.chmod(0o700)
    providers = {"fixture": {"baseUrl": "http://localhost.invalid", "apiKey": "dummy",
                             "models": [{"id": "test-one"}, {"id": "test-two"}]}}
    (root / "models.json").write_text(json.dumps({"providers": providers}))
    env = dict(_inherited(), PATH=str(root) + os.pathsep + os.environ["PATH"], PI_CODING_AGENT_DIR=str(root), PI_CODING_AGENT_SESSION_DIR=str(sessions))
    for cancel in (True, False):
        named_binding = "app.session.toggleNamedFilter" if cancel else "toggleSessionNamedFilter"
        path_binding = "app.session.togglePath" if cancel else "toggleSessionPath"
        sort_binding = "app.session.toggleSort" if cancel else "toggleSessionSort"
        (root / "keybindings.json").write_text(json.dumps({
            "resume": "f4", named_binding: "f6", path_binding: "f7", sort_binding: "f8"
        }))
        path_hint = b"Esc cancel"  # the last thing a frame draws
        master, slave = pty.openpty()
        original = termios.tcgetattr(slave)
        proc = subprocess.Popen([sys.argv[1], "--resume"], env=env, cwd=root,
                                stdin=slave, stdout=slave, stderr=slave)
        def until(marker, timeout=8):
            buf = bytearray()
            deadline = time.monotonic() + timeout
            while marker not in buf and marker not in plain(buf):
                assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], (marker, proc.poll(), buf)
                buf.extend(os.read(master, 32768))
            return bytes(buf)

        def plain(data):
            # The header colours its parts (Pi's /resume look); compare the text.
            return re.sub(rb" {2,}", b"  ", re.sub(rb"\x1b\[[0-9;]*m", b"", bytes(data)))

        try:
            first = until(path_hint, timeout=30)
            assert b"Atlas" in first and b"Zephyr" not in first, first
            assert b"f8 change order" in first and b"f7 path" in first and b"Names: all  Order: forks nested" in plain(first), first
            os.write(master, b"\x13")
            assert b"Names: all  Order: forks nested" in plain(until(path_hint))
            os.write(master, b"\x1b[19~")
            assert b"Names: all  Order: newest first" in plain(until(path_hint))
            os.write(master, b"\x1b[19~")
            assert b"Names: all  Order: best match" in plain(until(path_hint))
            os.write(master, b"\x1b[19~")
            assert b"Names: all  Order: forks nested" in plain(until(path_hint))
            path_prefix = str(sessions).encode()[:24]  # longer paths are clipped in the middle
            assert path_prefix not in first
            os.write(master, b"\x10")
            assert path_prefix not in until(path_hint)
            os.write(master, b"\x1b[18~")
            assert path_prefix in until(path_hint)
            os.write(master, b"\x1b[18~")
            assert path_prefix not in until(path_hint)
            assert b"f6 only named" in first and b"Names: all  Order: forks nested" in plain(first), first
            os.write(master, b"\x0e")
            assert b"Names: all  Order: forks nested" in plain(until(path_hint))
            os.write(master, b"\x1b[17~")
            assert b"Names: only named  Order: forks nested" in plain(until(path_hint))
            os.write(master, b"\x1b[17~")
            assert b"Names: all  Order: forks nested" in plain(until(path_hint))
            if cancel:
                os.write(master, b"\x1b[B")
                selected = re.search("→ [^ \x1b]+".encode(), plain(until(path_hint))).group()
                os.write(master, b"\x17")
                assert selected in plain(until(path_hint))
                os.write(master, b"A")
                assert b"Search: A" in until(path_hint)
                os.write(master, b"\x1b[127;5u")
                assert b"Search: A" in until(path_hint)
                os.write(master, b"\x17")
                assert b"type to filter" in until(path_hint)
                os.write(master, b"\x1b[127;5u")
                until(b"Enter delete")
                os.write(master, b"\x1b")
                until(path_hint)
                os.write(master, b"Remove me")
                until(b"Search: Remove me")
                os.write(master, b"\x04")
                until(b"Enter delete")
                replacement = disposable.with_suffix(".replacement")
                replacement.write_bytes(disposable.read_bytes())
                replacement.replace(disposable)
                os.write(master, b"\r")
                until(b"Session file changed during confirmation")
                assert disposable.exists()
                os.write(master, b"\x04")
                until(b"Enter delete")
                os.write(master, b"\r")
                # The fallback waits for an external trash command to finish.
                until(b"Session deleted", timeout=30)
                assert not disposable.exists()
                os.write(master, b"\x1b")
                until(b"No session selected")
            else:
                os.write(master, b"\t")
                assert b"Zephyr" in until(path_hint)
                os.write(master, "Ω".encode())
                filtered = until(path_hint)
                assert "→ Zephyr".encode() in filtered and b"Atlas" not in filtered
                os.write(master, b"\r")
                missing = until(b"Enter choose")
                assert b"cwd from session file does not exist" in missing and "→ Continue".encode() in missing, missing
                os.write(master, b"\r")
                until(b"history of Zephyr")
                os.write(master, b"/resume\r")
                until(path_hint)
                # Delete confirmation consumes unrelated input and Escape returns to the list.
                os.write(master, b"\x04")
                until(b"Enter delete")
                os.write(master, b"y\x1b")
                until(b"Ctrl+R rename")
                assert (sessions / "Atlas.jsonl").exists()
                os.write(master, b"\x12")
                until(b"Enter save")
                os.write(master, b"\x15Renamed Atlas\r")
                until("→ Renamed Atlas".encode())
                atlas = sessions / "Atlas.jsonl"
                record = json.loads(atlas.read_text().splitlines()[-1])
                assert record["name"] == "Renamed Atlas" and record["parentId"] == "b", record
                os.write(master, b"\x04")
                until(b"Enter delete")
                os.write(master, b"\r")
                until(b"Session moved to trash", timeout=30)
                assert not atlas.exists() and atlas.with_suffix(".jsonl.trashed").exists()
                # The only remaining session is active and lives outside the current folder.
                os.write(master, b"\t")
                until("→ ✓ Zephyr".encode())
                os.write(master, b"\x04")
                until(b"This session is open. Type /new, then delete it.")
                os.write(master, b"\x12")
                until(b"Enter save")
                os.write(master, "\x15Active Ω\r".encode())
                until("→ ✓ Active Ω".encode())
                os.write(master, b"\x1b")
                until(b"\x1b[7m \x1b[0m")
                os.write(master, b"/name\r")
                until("Session name: Active Ω".encode())
                os.write(master, b"/model fixture/test-\x01\r")
                screen = until(b"Esc cancel")
                assert b"test-one " in plain(screen) and b"test-two " in plain(screen), screen
                os.write(master, b"\x1b[B")
                screen = until(b"Esc cancel")
                assert "→   test-two".encode() in screen, screen
                # A seven-row window fits a single model. The filtered selection survives
                # both shrinking and expanding the selector without any keystrokes.
                fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 7, 48, 0, 0))
                screen = until(b"Esc cancel")
                assert "→   test-two".encode() in screen and b"test-one " not in plain(screen), screen
                fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
                screen = until(b"Esc cancel")
                assert "→   test-two".encode() in screen and b"test-one " in plain(screen), screen
                os.write(master, b"\r")
                until(b"Model: test-two")
                os.write(master, b"/model\r")
                screen = until(b"Esc cancel")
                assert "→ ✓ test-two".encode() in screen, screen
                os.write(master, b"\x1b")
                until(b"\x1b[7m \x1b[0m")
                project = root / "restored-project"
                project.mkdir()
                target = sessions / "destination.jsonl"
                records = [
                    dict(type="session", version=3, id="destination", cwd=str(project)),
                    dict(type="message", id="u", parentId=None, message=dict(role="user", content="restored history")),
                    dict(type="session_info", id="n", parentId="u", name="Destination"),
                ]
                target.write_text("".join(json.dumps(row) + "\n" for row in records))
                os.write(master, b"\x1bOS")
                until(path_hint)
                os.write(master, b"\tDestination")
                until(b"Search: Destination")
                os.write(master, b"\r")
                assert b"restored history" in until(b"Resumed session")
                os.write(master, b"!pwd > location\r")
                until(b"\x1b[7m \x1b[0m")
                # The command runs like a turn; /name during it cannot read the old name.
                # Keep reading: a full pseudoterminal blocks the frames it is painting.
                deadline = time.monotonic() + 10
                settled = None
                while settled is None or time.monotonic() < settled:
                    assert time.monotonic() < deadline
                    if select.select([master], [], [], 0.05)[0]:
                        os.read(master, 32768)
                    if settled is None and (project / "location").exists():
                        settled = time.monotonic() + 1
                os.write(master, b"/name\r")
                until(b"Session name: Destination")
                assert (project / "location").read_text().strip() == str(project)
                assert not (root / "location").exists()
                for accept in (False, True):
                    os.write(master, b"/resume\r")
                    until(path_hint)
                    os.write(master, b"\tActive")
                    until(b"Search: Active")
                    os.write(master, b"\r")
                    dialog = until(b"Enter choose")
                    assert b"Session cwd not found" in dialog and "→ Yes".encode() in dialog and b"No" in dialog, dialog
                    os.write(master, b"\r" if accept else b"\x1b[B\r")
                    result = until(b"Resumed session in current cwd" if accept else b"Resume cancelled")
                    if b"\x1b[7m \x1b[0m" not in result:
                        until(b"\x1b[7m \x1b[0m")
                    os.write(master, b"/name\r")
                    until(("Session name: " + ("Active Ω" if accept else "Destination")).encode())
                # Read the folder from a file: on screen a long path wraps.
                (project / "location").unlink()
                os.write(master, b"!pwd > location; echo folder-shown\r")
                until(b"Running")
                until(b"  folder-shown")
                assert (project / "location").read_text().strip() == str(project)
                os.write(master, b"/quit\r")
            assert drain_wait(proc, 5, master) == 0
            restored = termios.tcgetattr(slave)
            # Darwin sets PENDIN when stty returns a tty to canonical mode.
            restored[3] &= ~getattr(termios, "PENDIN", 0)
            original[3] &= ~getattr(termios, "PENDIN", 0)
            assert restored == original
        finally:
            proc.kill()
            proc.wait()
            os.close(master)
            os.close(slave)
