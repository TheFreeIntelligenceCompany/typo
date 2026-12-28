"""Verify terminal mode precedence, editing, and shutdown on a real PTY."""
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
import threading
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "reference"))
from pty_cells import Screen

ENTER = b"\x1b[?1049h"
LEAVE = b"\x1b[?1049l"
PROMPT = b"\x1b[7m \x1b[0m"
incoming = bytearray()
answer_count = 0

with tempfile.TemporaryDirectory() as tmp:
    root = pathlib.Path(tmp)
    curl = root / "curl"
    inline = f'"{sys.executable}" "{pathlib.Path(__file__).with_name("inline_body.py")}"'
    curl.write_text("""#!/bin/sh
""" + inline + """ > request
count=0
if test -f request-count; then read -r count < request-count; fi
count=$((count + 1))
echo "$count" > request-count
printf 'data: {"choices":[{"delta":{"content":"fixture answer%03d"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":1}}\n\n' "$count"
""")
    curl.chmod(0o700)
    env = dict(PATH=tmp + os.pathsep + os.environ["PATH"], HOME=tmp,
               PI_CODING_AGENT_DIR=tmp, OPENROUTER_API_KEY="fixture", PI_OFFLINE="1")
    (root / "models.json").write_text(json.dumps({"providers": {"fixture": {
        "api": "openai-completions", "apiKey": "dummy", "baseUrl": "https://fixture.invalid",
        "models": [{"id": "staging", "reasoning": True}, {"id": "production"}, {"id": "preview", "reasoning": True}]
    }}}))
    editor = root / "test-editor"
    editor.write_text(f"""#!{sys.executable}
import pathlib, sys, termios
path = pathlib.Path(sys.argv[2])
assert sys.argv[1] == "--wait" and path.name == "prompt.md"
assert path.parent.stat().st_mode & 0o777 == 0o700
flags = termios.tcgetattr(0)[3]
assert flags & termios.ICANON and flags & termios.ECHO
text = path.read_text()
pathlib.Path("editor-path").write_text(str(path))
pathlib.Path("editor-input").write_text(text)
path.write_bytes(bytes.fromhex("efbbbf") + b"edited prompt" + bytes([10]))
sys.exit(int(text == "retain"))
""")
    editor.chmod(0o700)
    env["VISUAL"] = "test-editor --wait"
    # Startup records the release marker on first run; seed it so each fresh
    # settings comparison below isolates the setting under test.
    version = "1.0.0"
    for config, flag, fullscreen in [
        ({}, [], True),
        ({"tuiMode": "fullscreen"}, ["--tui-mode", "regular"], False),
        ({"tuiMode": "regular"}, [], False),
        ({"tuiMode": "regular", "fullscreenExitOutput": "transcript"},
         ["--tui-mode", "fullscreen"], True),
    ]:
        if fullscreen and flag:
            config.update(defaultProvider="fixture", defaultModel="production",
                          enabledModels=["fixture/production", "fixture/staging:low", "fixture/preview:high"])
        if not fullscreen and flag:
            config["enabledModels"] = ["fixture/production"]
        config = {"lastChangelogVersion": version, "editorPaddingX": 0, "fullscreenBottomMargin": 0, **config}
        (root / "settings.json").write_text(json.dumps(config))
        bindings = root / "keybindings.json"
        key_config = {"tui.editor.historyPrevious": ["alt+p", "ctrl+o"],
                      "tui.editor.historyNext": "alt+n"}
        if not fullscreen and flag:
            key_config["app.editor.external"] = "f1"
            key_config["tui.editor.deleteWordBackward"] = "ctrl+backspace"
        bindings.write_text(json.dumps(key_config))
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
        original = termios.tcgetattr(slave)
        proc = subprocess.Popen([sys.argv[1], "--session-dir", str(root / "transcripts"), *flag], env=env, cwd=tmp,
                                stdin=slave, stdout=slave, stderr=slave)
        session_first_request = answer_count
        incoming.clear()
        reading = [True]

        def pump():
            while reading[0]:
                try:
                    if select.select([master], [], [], 0.05)[0]:
                        incoming.extend(os.read(master, 16384))
                except OSError:
                    return

        reader = threading.Thread(target=pump, daemon=True)
        reader.start()

        def until(marker, timeout=None):
            if timeout is None:
                timeout = 30 if marker == b"fixture answer" else 5
            deadline = time.monotonic() + timeout
            while True:
                end = incoming.find(marker)
                if end >= 0:
                    end += len(marker)
                    output = bytes(incoming[:end])
                    incoming.clear()
                    return output
                assert time.monotonic() < deadline, (marker, proc.poll(), bytes(incoming))
                time.sleep(0.005)

        def next_answer(marker=b"fixture answer", *, wait_for_idle=True):
            global answer_count
            answer_count += 1
            answer = marker + f"{answer_count:03}".encode()
            if wait_for_idle:
                # Only the idle editor's refreshed footer includes the just-finished
                # request. A live reply can precede the handoff to nested selectors.
                output = until(f"↓{answer_count - session_first_request} ".encode(), timeout=30)
                assert answer in output, output
                return output
            return until(answer, timeout=30)

        try:
            assert (ENTER in until(PROMPT, timeout=30)) == fullscreen
            if fullscreen:
                follow_up = b"\x1b[57414;3u" if flag else b"\x1b[13;3u"
                os.write(master, "abδ".encode() + b"\x1b[D\x1b[200~multi\nline\x1b[201~" + follow_up)
            else:
                draft = b"regular prompt temporary\x1b[127;5u" if flag else b"regular prompt"
                os.write(master, draft + b"\x1b\r")
            # The first provider turn launches the fixture transport subprocess.
            next_answer()
            config_line = (root / "request").read_text().splitlines()[-1]
            payload = json.loads(json.loads(config_line.removeprefix("data-binary = ")))
            expected = "abmulti\nlineδ" if fullscreen else "regular prompt"
            assert payload["messages"][-1]["content"][0]["text"] == expected, payload["messages"][-1]
            if fullscreen and flag:
                # Cycling twice in opposite directions must preserve the multiline draft and cursor.
                os.write(master, b"upper\x0alower\x02\x10")
                until(b"Switched to staging (thinking: low)")
                os.write(master, b"\x1b[112;6u")
                until(b"Switched to production")
                os.write(master, b"\x1b[Z")
                until(b"Current model does not support thinking")
                os.write(master, b"\x1b[27;6;112~")
                until(b"Switched to preview (thinking: high)")
                os.write(master, b"\x1b[9;2u")
                until(b"Thinking level: off")
                os.write(master, b"\x1b[Z")
                until(b"Thinking level: minimal")
                os.write(master, b"!\r")
                next_answer()
                line = (root / "request").read_text().splitlines()[-1]
                body = json.loads(json.loads(line.removeprefix("data-binary = ")))
                assert body["model"] == "preview" and body["messages"][-1]["content"][0]["text"] == "upper\nlowe!r"
                # The level picked is remembered for this model, and nothing else changes.
                remembered = lambda level: dict(config, modelThinkingLevels={"fixture/preview": level})
                assert json.loads((root / "settings.json").read_text()) == remembered("minimal")
                os.write(master, b"/thinking MAX\x01\r")
                until(b'Unknown thinking level "MAX". Available levels: off, minimal, low, medium,')
                os.write(master, b"/thinking LOW\x01\r")
                until(b"Thinking level: low")
                os.write(master, b"/thinking\r")
                screen = until(b"Ctrl+S make default")
                assert "✓ low".encode() in screen and b"medium" in screen and b"default" in screen
                os.write(master, b"\x1b")
                until(PROMPT)
                assert json.loads((root / "settings.json").read_text()) == remembered("low")
                picker_keys = json.loads(bindings.read_text())
                picker_keys["app.thinking.save"] = "f8"
                bindings.write_text(json.dumps(picker_keys))
                os.write(master, b"/thinking\r")
                until(b"f8 make default")
                os.write(master, b"light\x1b[19~")
                until(b"Default thinking level: low")
                os.write(master, b"/thinking high\x01\r")
                until(b"Thinking level: high")
                assert json.loads((root / "settings.json").read_text()) == dict(remembered("high"), defaultThinkingLevel="low")
                out = subprocess.run([sys.argv[1], "--mode", "rpc", "--no-session", "--model", "fixture/preview",
                                      "--models", "fixture/preview"], input=b'{"type":"get_state"}\n', cwd=tmp,
                                     env=env, capture_output=True, check=True, timeout=5)
                state = next(json.loads(line)["data"] for line in out.stdout.splitlines()
                             if json.loads(line).get("command") == "get_state")
                assert state["thinkingLevel"] == "high"
            if not fullscreen:
                # Recall the previous prompt on the main screen, modify it, and submit.
                os.write(master, b"\x1b[A\x01\x1b[200~first\n\x1b[201~\r")
                shown = next_answer()
                assert ENTER not in shown and LEAVE not in shown
                line = (root / "request").read_text().splitlines()[-1]
                body = json.loads(json.loads(line.removeprefix("data-binary = ")))
                assert body["messages"][-1]["content"][0]["text"] == "first\nregular prompt"
                picker_keys = json.loads(bindings.read_text())
                picker_keys["tui.select.cancel"] = "alt+q"
                bindings.write_text(json.dumps(picker_keys))
                os.write(master, b"/model\r")
                assert ENTER in until(b"alt+q cancel")
                os.write(master, b"\x1bq")
                returned = until(PROMPT)
                assert LEAVE in returned and b"fixture answer" not in returned
                # Select and persist a model, preserving other settings and verifying a fresh process.
                saved_key = b"\x13"
                if flag:
                    picker_keys["app.models.save"] = "f6"
                    picker_keys["tui.input.tab"] = "f7"
                    picker_keys["tui.select.confirm"] = "enter"
                    bindings.write_text(json.dumps(picker_keys))
                    saved_key = b"\x1b[17~"
                os.write(master, b"/model fixture/staging\x01\r" if flag else b"/model stagi\x01\r")
                until(b"Enter choose")
                if flag:
                    os.write(master, b"\x1b[18~")
                    until(b"Showing: all models   f7 favourites")
                os.write(master, saved_key)
                until(b"Default model: fixture/staging")
                saved = json.loads((root / "settings.json").read_text())
                expected_settings = dict(config, defaultProvider="fixture", defaultModel="staging")
                if flag:
                    expected_settings["enabledModels"] = ["fixture/production", "fixture/staging"]
                assert saved == expected_settings
                os.write(master, b"/model produ\x01\r")
                until(b"Enter choose")
                os.write(master, b"\x1bOM")
                until(b"Model: production")
                assert json.loads((root / "settings.json").read_text()) == saved
                out = subprocess.run([sys.argv[1], "--mode", "rpc", "--no-session"],
                                     input=b'{"type":"get_state"}\n', cwd=tmp, env=env,
                                     capture_output=True, check=True, timeout=5)
                model = next(json.loads(line)["data"]["model"] for line in out.stdout.splitlines()
                             if json.loads(line).get("command") == "get_state")
                assert (model["provider"], model["id"]) == ("fixture", "staging")
                os.write(master, b"inline draft" + (b"\x1b[11~" if flag else b"\x07"))
                edited = until(b"edited prompt")
                assert ENTER not in edited and LEAVE not in edited
                assert (root / "editor-input").read_text() == "inline draft"
                os.write(master, b"\x1bOM")
                next_answer()
            if fullscreen and not flag:
                # Resize without any keypress. The caret was two positions left of
                # the end and must stay there when the prompt wraps onto three rows.
                os.write(master, b"1234567890ABCDEFGHIJklmno\x02\x02")
                until(b"\r\x1b[23C")
                fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 8, 13, 0, 0))
                resized = until(b"\r\x1b[11C")
                assert b"\r\n1234567890AB " in resized, resized
                assert b"\r\nCDEFGHIJklm\x1b[7mn\x1b[0m " in resized, resized
                assert b"\r\no " in resized, resized
                os.write(master, b"\x1b[A!\r")
                output = next_answer(b"answer", wait_for_idle=False)
                screen = Screen(13, 8)
                screen.feed(resized)
                screen.feed(output)
                rows = [row["text"].strip() for row in screen.all_rows()]
                assert ("fixture", f"answer{answer_count:03}") in zip(rows, rows[1:]), rows
                line = (root / "request").read_text().splitlines()[-1]
                messages = json.loads(json.loads(line.removeprefix("data-binary = ")))["messages"]
                assert messages[-1]["content"][0]["text"] == "1234567890A!BCDEFGHIJklmno"
                fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
                # Confirm the live editor abbreviates a large paste, then exercise cursor
                # motion, removal, undo, and replay through the actual provider request.
                pasted = "original 😀" * 120
                os.write(master, b"prefix " + b"\x1b[200~" + pasted.encode() + b"\x1b[201~")
                shown = until(b"[paste #1 1320 chars]")
                assert b"original" not in shown
                os.write(master, b"\x7f\x1f\x02(\x06)\r")
                next_answer()
                line = (root / "request").read_text().splitlines()[-1]
                messages = json.loads(json.loads(line.removeprefix("data-binary = ")))["messages"]
                assert messages[-1]["content"][0]["text"] == "prefix (" + pasted + ")"
                # Pi's out-of-order marker test also checks the displayed IDs and undo.
                def bracketed(value):
                    return b"\x1b[200~" + value.encode() + b"\x1b[201~"

                # A vertical move can land inside a paste marker or a wide grapheme.
                # Repeated arrows must retain the original column in both directions.
                os.write(master, b"abcdef\n" + bracketed("x" * 1001) + b"\n123456\x01"
                               + b"\x06" * 3 + b"\x1b[A\x1b[A!\r")
                next_answer()
                line = (root / "request").read_text().splitlines()[-1]
                messages = json.loads(json.loads(line.removeprefix("data-binary = ")))["messages"]
                assert messages[-1]["content"][0]["text"] == "abc!def\n" + "x" * 1001 + "\n123456", repr(messages[-1]["content"][0]["text"])

                first, second, third = ("a" * 1001, "b" * 1002, "c" * 1003)
                for restore in [False, True]:
                    os.write(master, bracketed(first) + b"\x01" + bracketed(second)
                                   + b"\x01" + bracketed(third) + b"\x05\x7f")
                    until(b"[paste #2 1003 chars][paste #1 1002 chars]")
                    if restore:
                        os.write(master, b"\x1f")
                        until(b"[paste #3 1003 chars][paste #2 1002 chars][paste #1 1001 chars]")
                    os.write(master, b"\r")
                    next_answer()
                    line = (root / "request").read_text().splitlines()[-1]
                    messages = json.loads(json.loads(line.removeprefix("data-binary = ")))["messages"]
                    assert messages[-1]["content"][0]["text"] == third + second + (first if restore else "")
                for initial, marker, expected in [
                    (b"\x1b[200~" + pasted.encode() + b"\x1b[201~", b"edited prompt", "edited prompt!"),
                    (b"retain\x02", b"External editor failed", "retai!n"),
                ]:
                    os.write(master, initial + b"\x07")
                    until(marker)
                    assert (root / "editor-input").read_text() == (pasted if expected.startswith("edited") else "retain")
                    assert not pathlib.Path((root / "editor-path").read_text()).parent.exists()
                    os.write(master, b"!\r")
                    next_answer()
                    line = (root / "request").read_text().splitlines()[-1]
                    body = json.loads(json.loads(line.removeprefix("data-binary = ")))
                    assert body["messages"][-1]["content"][0]["text"] == expected
                # Undo restores the abbreviated paste and the cursor that preceded it.
                os.write(master, b"prefix" + b"\x1b[200~" + pasted.encode() + b"\x1b[201~\x02\x07")
                # "edited prompt!" from the last turn is already on screen; wait for
                # typo to take the terminal back from the editor before typing.
                # Both can arrive at once, and `until` drops what follows its marker.
                deadline = time.monotonic() + 5
                while b"edited prompt" not in bytes(incoming).partition(b"\x1b[?2004h")[2]:
                    assert time.monotonic() < deadline, bytes(incoming)
                    time.sleep(0.005)
                incoming.clear()
                os.write(master, b"\x1f!\r")
                next_answer()
                line = (root / "request").read_text().splitlines()[-1]
                body = json.loads(json.loads(line.removeprefix("data-binary = ")))
                assert body["messages"][-1]["content"][0]["text"] == "prefix!" + pasted, repr(body["messages"][-1]["content"][0]["text"][:80])
                # Drive each edit through the terminal and check exactly what reached the model.
                cases = [
                    (b"first\\\rsecond", "first\nsecond"),
                    (b"ab\\cd\x02\x02\r!", "ab\n!cd"),
                    (b"abc\\\r\x1f\x1f!", "abc\\!"),
                    (b"ab\x1b[13;2~cd", "ab\ncd"),
                    (b"abc\x02\x1b[3;2~!", "ab!"),
                    (b"draft\x01\x1b[A\x7f\x1b[B?", "ab!?"),
                    (b"banana\x01\x1da!", "b!anana"),
                    (b"banana\x01\x1daa\x1dax", "baanxana"),
                    ("alpha\nβeta".replace("\n", "\x0a").encode() + b"\x1b\x1dl!", "a!lpha\nβeta"),
                    (b"abc\x01\x1d\x1dZ", "Zabc"),
                    (b"abc\x01\x1d\x05!", "abc!"),
                    (b"abc\x01" + b"\x1b[93;5ub!\x1b[93;7ua?", "?a!bc"),
                    (b"a\x1b[32;2ub", "a b"),
                    (b"\x0a".join(bytes([n]) for n in range(65, 75)) + b"\x1b[5;5~!", "A\nB\nC!\nD\nE\nF\nG\nH\nI\nJ"),
                    (b"ab\x0acd\x01\x1b[5;5~\x1b[6;5~!", "ab\n!cd"),
                    (b"\x1b[97u\x1b[98:66;2u\x1b[27;1;946~\x1b[57400u\x1b[97;1:3u", "aBβ1"),
                    (b"abc\x1b[97;5u\x1b[57351u!\x1b[57357;5u?", "a!bc?"),
                    (b"target words\x01\x1b[93;5u\x1b[93;5:3uwX", "target Xwords"),
                    (b"a\x1b[97;1:3ub\x1fX", "X"),
                    (b"one three\x1b[57417;69:2utwo \x1b[57357;5u!", "one two three!"),
                    (b"one two\x1b[98;3:3ux\x1b[27;3;98~\x1b[100;3u?", "one ?"),
                    (b"a\x1b[57414;2ub", "a\nb"),
                    (b"abc\x1b[1092::97;5uX\x1b[1092::97u", "Xфabc"),
                    (b"x" * 100 + b"\x1b[A!", "x" * 21 + "!" + "x" * 79),
                    (b"abcdef\x0ax\x0a123456\x1b[A\x1b[A!","abcdef!\nx\n123456"),
                    (b"abc\x0adef\x02\x1b[AX\x1b[BY", "abXc\ndefY"),
                    (b"draft\x1b[A\x1b[A\x1b[B\x1b[B\x1b[B\x1b[B", "draft"),
                    (b"see\x1b[200~/tmp/file\trow\x1b[106;5unext\x1b[201~", "see /tmp/file    row\nnext"),
                    (b"one two three\x1f!", "one two!"),
                    (b"one two\x01\x1bf\x0bX\x19", "oneX two"),
                    (b"old\x15new\x15\x19\x1by", "old"),
                    (b"file/name.rs\x17\x17!\x19", "file/name!.rs"),
                    (b"keep word\x1b[127;5u\x1b[27;5;127~", "keep word"),
                    (b"one three\x1b[1;5Dtwo \x05", "one two three"),
                    (b"one two\x1bOdX\x1bOcY", "one XtwoY"),
                    ("你好，世界".encode() + b"\x1b[1;5DX", "你好，X世界"),
                    ("你好，世界".encode() + b"\x01\x1b[1;5CX", "你好X，世界"),
                    ("你好，世界".encode() + b"\x17", "你好，"),
                    ("こんにちは世界".encode() + b"\x1b[1;5DX", "こんにちはX世界"),
                    (b"abcd\x02\x02\x1b[3~X\x06!", "abXd!"),
                    (b"ab\x0acd\x01X\x05Y", "ab\nXcdY"),
                    (b"ab\x0acd\x1b[7^X\x1b[8^Y", "ab\nXcdY"),
                    (b"a\x1b[13;2ub\x01\x15", "ab"),
                    ("👩🏽‍🔬Z".encode() + b"\x02\x7f", "Z"),
                    (b"a\x1b[200~b\r\nc\x1b[201~\x1f!", "a!"),
                    (b"first second\x01\x1bd\x1bd\x19!", "first second!"),
                ]
                long_text = "0123456789" * 2000
                start, end = b"\x1b[200~", b"\x1b[201~"
                cases.append((start + long_text.encode() + end + start + b"more" + end + b"!",
                              long_text + "more!"))
                for keys, prompt in cases:
                    os.write(master, keys + b"\r")
                    next_answer()
                    line = (root / "request").read_text().splitlines()[-1]
                    body = json.loads(json.loads(line.removeprefix("data-binary = ")))
                    assert body["messages"][-1]["content"][0]["text"] == prompt, (keys, body["messages"][-1])
                # The bytes after this paste belong to the nested picker and to the
                # main editor after the picker closes, all in one terminal write.
                os.write(master, start + b"/model" + end + b"\r\x03/name typeahead verified\r")
                until(b"Session name set: typeahead verified")
            # Open a nested model selector without submitting the draft, cancel, then select.
            os.write(master, b"keep\x0adraft\x02\x0c")
            until(b"Enter choose")
            os.write(master, b"\x1bq" if not fullscreen else b"\x1b")
            until(b"draf\x1b[7mt\x1b[0m")
            os.write(master, b"X\x1b[108;5u")
            until(b"Enter choose")
            os.write(master, b"production\r")
            until(b"Model: production")
            os.write(master, b"Y\r")
            next_answer()
            line = (root / "request").read_text().splitlines()[-1]
            body = json.loads(json.loads(line.removeprefix("data-binary = ")))
            assert body["model"] == "production" and body["messages"][-1]["content"][0]["text"] == "keep\ndrafXYt"
            # Dedicated history actions bypass row navigation and preserve the draft caret.
            os.write(master, b"left\x0aright\x02\x1bp\x1bn!\r")
            next_answer()
            line = (root / "request").read_text().splitlines()[-1]
            body = json.loads(json.loads(line.removeprefix("data-binary = ")))
            assert body["messages"][-1]["content"][0]["text"] == "left\nrigh!t"
            os.write(master, b"unused\x1b[111;5uX\r")
            next_answer()
            line = (root / "request").read_text().splitlines()[-1]
            body = json.loads(json.loads(line.removeprefix("data-binary = ")))
            assert body["messages"][-1]["content"][0]["text"] == "Xleft\nrigh!t"
            bindings.write_text(json.dumps({"cursorLineStart": ["alt+z", "f6", "ctrl+home"], "tui.editor.undo": [], "app.model.select": "f2", "tui.editor.historyPrevious": "ctrl+p", "newSession": "f5", "app.message.followUp": "f7"}))
            os.write(master, b"/reload\r")
            until(b"Reloaded keybindings")
            os.write(master, b"remapdraft\x0c\x1b[12~")
            until(b"Enter choose")
            os.write(master, b"\x03")
            until(b"remapdraft")
            os.write(master, b"\x01!\x1b[113::122;3u\x1b[1103::122;67:3u.\x1b[1103::122;67:2uY\x1b[17~X\x1b[7^Z\x1f\r")
            next_answer()
            line = (root / "request").read_text().splitlines()[-1]
            body = json.loads(json.loads(line.removeprefix("data-binary = ")))
            assert body["messages"][-1]["content"][0]["text"] == "ZXYremapdraft!."
            # A history binding takes precedence over the default model-cycle binding.
            os.write(master, b"discard\x10H\x1b[18~")
            next_answer()
            line = (root / "request").read_text().splitlines()[-1]
            body = json.loads(json.loads(line.removeprefix("data-binary = ")))
            assert body["messages"][-1]["content"][0]["text"] == "HZXYremapdraft!."
            if not fullscreen and not flag:
                os.write(master, b"\x14")
                assert ENTER not in until(b"Thinking blocks: hidden")
                assert json.loads((root / "settings.json").read_text())["hideThinkingBlock"] is True
                os.write(master, b"\x14")
                assert ENTER not in until(b"Thinking blocks: visible")
                assert json.loads((root / "settings.json").read_text())["hideThinkingBlock"] is False
                os.write(master, b"\x0f")
                assert ENTER not in until(b"Tool output: expanded")
                os.write(master, b"\x0f")
                assert ENTER not in until(b"Tool output: collapsed")
            if fullscreen and flag:
                os.write(master, b"/name previous session\r")
                until(b"Session name set: previous session")
                os.write(master, b"\x1b[15~")
                until(b"New session")
                session_first_request = answer_count
                os.write(master, b"/name\r")
                until(b"Usage: /name <name>")
                os.write(master, b"first prompt in the new session\r")
                next_answer()
                line = (root / "request").read_text().splitlines()[-1]
                messages = json.loads(json.loads(line.removeprefix("data-binary = ")))["messages"]
                assert [m["content"][0]["text"] for m in messages if m["role"] == "user"] == ["first prompt in the new session"]
            if fullscreen:
                # Recall the last prompt, cancel the draft, then quit with Ctrl+D.
                os.write(master, b"\x1b[A\x03\x04")
            elif flag:
                # A single interrupt at an empty prompt keeps it open. A pair within
                # 500ms exits even when text is typed or submitted between presses.
                os.write(master, b"\x03")
                until(PROMPT)
                time.sleep(0.55)
                # Use a read-only command so the two presses do not straddle
                # a disk write. Paste the command as one editor action.
                os.write(master, b"clear this\x03\x1b[200~/name\x1b[201~\rX\x03")
            else:
                updated = json.loads(bindings.read_text())
                updated["app.exit"] = "ctrl+-"
                bindings.write_text(json.dumps(updated))
                os.write(master, b"/reload\r")
                until(b"Reloaded keybindings")
                os.write(master, b"\x1f")
            remaining = bytearray(until(b"To resume this session:"))
            if not fullscreen and flag:
                assert b"Usage: /name <name>" in remaining or b"Session name: " in remaining, remaining
            assert proc.wait(timeout=5) == 0
            restored = termios.tcgetattr(slave)
            restored[3] &= ~getattr(termios, "PENDIN", 0)
            original[3] &= ~getattr(termios, "PENDIN", 0)
            assert restored == original
            reading[0] = False
            reader.join(timeout=1)
            remaining.extend(incoming)
            assert (LEAVE in remaining) == fullscreen, remaining
            assert b"To resume this session:" in remaining, remaining
            if fullscreen:
                after = remaining.split(LEAVE, 1)[1]
                assert (b"fixture answer" in after) == (config.get("fullscreenExitOutput") == "transcript"), after
        finally:
            reading[0] = False
            reader.join(timeout=1)
            proc.kill()
            proc.wait()
            os.close(slave)
            os.close(master)

    # Losing a PTY must terminate even when the child has no controlling terminal
    # and consequently receives no SIGHUP from the kernel.
    master, slave = pty.openpty()
    proc = subprocess.Popen([sys.argv[1], "--no-session"], env=env, cwd=tmp,
                            stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)
    try:
        output = bytearray()
        while PROMPT not in output:
            assert select.select([master], [], [], 5)[0]
            output.extend(os.read(master, 16384))
        os.close(master)
        proc.wait(timeout=5)
    finally:
        proc.kill()
        proc.wait()
