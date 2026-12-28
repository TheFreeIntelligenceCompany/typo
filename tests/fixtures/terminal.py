"""Exercise the terminal entry point with a real PTY and a controlled transport."""
import fcntl
import json
import os
import pathlib
import pty
import re
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time

from pty_helpers import drain_wait

with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp)
    (root / "settings.json").write_text(json.dumps({"terminal":{"showTerminalProgress":True}}))
    curl = root / "curl"
    inline = f'"{sys.executable}" "{pathlib.Path(__file__).with_name("inline_body.py")}"'
    curl.write_text("""#!/bin/sh
[ -f requests ] || sleep 1.3
""" + inline + """ >> requests
printf 'data: %s\n\n' '{"model":"physical-model","id":"chat-id","choices":[{"delta":{"content":"terminal answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":3,"prompt_tokens_details":{"cached_tokens":4}}}'
""")
    curl.chmod(0o700)
    for name in ("pbcopy", "wl-copy"):
        clipboard = root / name
        clipboard.write_text("#!/bin/sh\nprintf '%s' \"$0\" > copy-helper\nexec cat > copied\n")
        clipboard.chmod(0o700)
    extension = root / "session-events.cjs"
    extension.write_text("""const fs = require("node:fs");
module.exports = pi => {
    pi.registerCommand("finish", {handler:(_args,ctx) => ctx.shutdown()});
    pi.registerCommand("name", {handler:() => fs.writeFileSync("wrong-command","extension")});
    pi.on("input", (event, ctx) => {
        if (!fs.existsSync("capture-command-input")) return;
        fs.appendFileSync("captured-command-input", JSON.stringify(event.text)+"\\n");
        ctx.ui.notify("Received prompt");
        return {action:"handled"};
    });
    pi.registerCommand("catalog", {handler:() => {
        const commands = pi.getCommands();
        commands.pop();
        fs.writeFileSync("catalog-result", JSON.stringify(pi.getCommands()));
        fs.writeFileSync("settings-view", JSON.stringify(pi.getSettings()));
    }});
    if (!fs.existsSync("remove-f3")) pi.registerShortcut("F3", {description:"Complete test command", handler:async ctx => {
        fs.writeFileSync("shortcut-draft",ctx.ui.getEditorText());
        ctx.ui.setEditorText("/name morning");
    }});
    pi.registerShortcut("F4", {description:"Select fixture model", handler:async ctx => {
        const selected = await pi.setModel(ctx.modelRegistry.find("openrouter","openai/gpt-4o-mini"));
        fs.writeFileSync("shortcut-model", JSON.stringify([selected,ctx.model.id]));
    }});
    pi.registerShortcut("ctrl+x", {description:"Reclaimed copy key", handler:ctx => ctx.ui.setEditorText("/name")});

    for (const name of ["model_select","session_info_changed"]) {
        pi.on(name,(event,ctx)=>fs.appendFileSync("selection",JSON.stringify({
            type:name,selected:event.model?.id ?? event.name,active:ctx.model?.id,source:event.source
        })+"\\n"));
    }
    pi.on("session_info_changed", (event,ctx)=>ctx.ui.setTitle("Review " + String.fromCharCode(7,27) + event.name));
    pi.on("session_before_fork", event => ({cancel:event.position === "at" && fs.existsSync("cancel-clone")}));
    pi.on("session_before_switch", () => ({cancel:fs.existsSync("cancel-switch")}));
    for (const name of ["session_start", "session_shutdown"]) {
        pi.on(name, (event, ctx) => fs.appendFileSync("session-events", JSON.stringify({
            event, name:pi.getSessionName(), contextName:ctx.sessionManager.getSessionName(), id:ctx.sessionManager.getSessionId(), file:ctx.sessionManager.getSessionFile(), idle:ctx.isIdle()
        }) + "\\n"));
    }
};""")
    project_extensions = root / ".pi" / "extensions"
    project_extensions.mkdir(parents=True)
    (project_extensions / "trusted.js").write_text(
        'import fs from "node:fs"; export default () => { fs.writeFileSync("trusted-loaded","yes"); };')
    master, slave = pty.openpty()
    # The fixture answers in one provider's wire format and asserts OpenRouter below, so it must
    # not inherit a key for another: `anthropic` and `openai` come before `openrouter` in
    # `DEFAULT_MODELS`, so an ambient key wins the automatic choice. `HOME` and `TYPO_AGENT_DIR`
    # point at the temp root for the same reason - locally installed skills add `search_skills` to
    # the declared tools and fail the comparison of that set, and `TYPO_AGENT_DIR` is preferred
    # over `PI_CODING_AGENT_DIR` (`src/resources.rs`), so without it a developer's real settings,
    # credentials and trust decisions reach a fixture that goes on to change trust.
    inherited = {
        k: v
        for k, v in os.environ.items()
        if not k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN"))
    }
    env = dict(inherited, HOME=temp, USERPROFILE=temp, TYPO_AGENT_DIR=temp, PI_CODING_AGENT_DIR=temp, PI_PACKAGE_DIR=temp, OPENROUTER_API_KEY="dummy",
               PI_OFFLINE="1", WAYLAND_DISPLAY="clipboard-fixture", PATH=temp + os.pathsep + os.environ["PATH"])
    proc = subprocess.Popen([sys.argv[1], "--no-session", "-e", str(extension), "first question"], env=env,
                            cwd=temp, stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)

    # The editor ends with its bottom border and a cursor-up escape. A command
    # may be followed by a terminal title or progress update before that redraw.
    def prompt_ready(data):
        at = data.rfind(b"\x1b[7m")
        return at >= 0 and re.search(rb"\x1b\[\d+A\r(?:\x1b\[\d+C)?(?:\x1b\[\?25[hl])?(?:\x1b\[\?2026l)?\Z", data[at:]) is not None

    def check_clipboard(data):
        if b"Clipboard unavailable" in data:
            helper = root / "copy-helper"
            captured = root / "copied"
            raise AssertionError(("Clipboard unavailable", helper.read_text() if helper.exists() else "helper never started",
                                  captured.read_bytes() if captured.exists() else "no clipboard output"))

    def read_prompt(required=b"", timeout=30):
        data = bytearray()
        deadline = time.monotonic() + timeout
        while required not in data or not prompt_ready(data):
            assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], data
            data.extend(os.read(master, 8192))
            if required == b"Copied last agent message to clipboard":
                check_clipboard(data)
        while select.select([master], [], [], 0.5)[0]:
            data.extend(os.read(master, 8192))
        return bytes(data)

    def copy_shortcut(keys):
        (root / "copied").unlink()
        (root / "copy-helper").unlink()
        os.write(master, keys)
        data = bytearray()
        deadline = time.monotonic() + 30
        while b"Copied last agent message to clipboard" not in data:
            assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], data
            data.extend(os.read(master, 8192))
            check_clipboard(data)
        assert (root / "copied").read_text() == "terminal answer"

    def send(text, required=b""):
        os.write(master, text.encode() + b"\r")
        return read_prompt(required)

    def session_report(required=b"Status:"):
        # /session is taller than 24 rows and its paths wrap at 80 columns; give the
        # viewport room so every line is painted whole, then restore the size.
        fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", 60, 400, 0, 0))
        read_prompt()
        # Labels are dim, like Pi: drop styling so "Name: x" reads as one string.
        report = re.sub(rb"\x1b\[[0-9;]*m", b"", send("/session", required))
        fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
        read_prompt()
        return report

    try:
        trust_screen = bytearray()
        deadline = time.monotonic() + 30
        while b"Esc skip" not in trust_screen:
            assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], trust_screen
            trust_screen.extend(os.read(master, 8192))
        assert b"Trust this folder?" in trust_screen and b"Trust this session only" in trust_screen and b"This folder contains:" in trust_screen
        assert not (root / "trusted-loaded").exists()
        os.write(master, b"j\r")  # the cursor starts on "Don't trust this time"; one down is "Trust this session only"
        opening = read_prompt(b"terminal answer", timeout=30)
        assert (root / "trusted-loaded").read_text() == "yes"
        assert not (root / "trust.json").exists()
        directory = os.fsencode(root.name)
        title = b"\x1b]0;typo - "
        assert title + directory + b"\x07" in opening, opening
        assert b"terminal answer" in opening
        assert opening.count(b"\x1b]9;4;3\x07") >= 2, opening
        assert opening.rfind(b"\x1b]9;4;0\x07") > opening.rfind(b"\x1b]9;4;3\x07"), opening
        before_copy = (root / "requests").read_bytes()
        send("/copy", b"Copied last agent message to clipboard")
        assert (root / "copied").read_text() == "terminal answer"
        assert (root / "requests").read_bytes() == before_copy
        changelog = root / "CHANGELOG.md"
        changelog.write_text("## 1.0.0\n\n- Local package release note\n")
        notes = send("/changelog", b"Local package release note")
        assert b"What's New" in notes and b"1.0.0" in notes
        changelog.unlink()
        send("/changelog", b"No changelog entries found.")
        assert (root / "requests").read_bytes() == before_copy
        # /hotkeys is a transcript notice taller than 24 rows; paint it whole, as for /session.
        fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", 80, 400, 0, 0))
        read_prompt()
        hotkeys = send("/hotkeys", b"Keyboard Shortcuts")
        fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
        read_prompt()
        assert all(label in hotkeys for label in (b"Keyboard Shortcuts", b"Navigation", b"Editing", b"Ctrl+X"))
        copy_shortcut(b"\x18")
        assert (root / "requests").read_bytes() == before_copy
        assert b"Complete test command" in hotkeys and b"Reclaimed copy key" not in hotkeys
        os.write(master, b"old draft\x1bOR\r")
        rename = read_prompt(b"Session name set: morning")
        assert (root / "shortcut-draft").read_text() == "old draft"

        assert rename.index(title + b"morning - " + directory + b"\x07") < rename.index(b"\x1b]0;Review morning\x07"), rename
        assert b"morning" in send("/name")
        send("/catalog")
        catalog = json.loads((root / "catalog-result").read_text())
        assert [c["name"] for c in catalog if c["source"]=="extension"] == ["finish", "name", "catalog", "llama", "mcp"], catalog
        assert next(c for c in catalog if c["name"]=="llama")["sourceInfo"]["path"]=="builtin:llama.cpp"
        assert not (root / "wrong-command").exists()
        stats = session_report(b"(13 tokens)")
        for part in [b"Name: morning", b"File: In-memory", b"User: 1", b"Assistant: 1",
                     b"Tools: 0 calls, 0 results", b"Input: 10", b"Cached: 4 (40.0%)", b"Output: 3", b"Total: 13", b"openrouter/physical-model:", b"(13 tokens)"]:
            assert part in stats, (part, stats)
        (root / "capture-command-input").touch()
        # A command that takes no words refuses them here; only the last line is a message.
        for name in ("new", "clone", "session", "fork", "tree", "resume"):
            refusal = b"Usage: /resume" if name == "resume" else f'Unexpected arguments for "/{name}"'.encode()
            assert refusal in send(f"/{name} with notes", refusal), name
        assert b"Received prompt" in send("/name\nheading")
        assert [json.loads(line) for line in (root / "captured-command-input").read_text().splitlines()] == ["/name\nheading"]
        (root / "capture-command-input").unlink()
        assert b"Name: morning" in session_report(b" morning\x1b")
        assert b"Model: openai/gpt-4o-mini" in send("/model OPENROUTER/OpenAI/GPT-4O-MINI\x01", b"Model: openai/gpt-4o-mini")
        selected = [json.loads(line) for line in (root / "selection").read_text().splitlines()]
        assert selected[0]["type"] == "session_info_changed" and selected[0]["selected"] == "morning"
        assert selected[1] == dict(type="model_select",selected="openai/gpt-4o-mini",
                                   active="openai/gpt-4o-mini",source="set")
        (root / "cancel-clone").touch()
        assert b"Clone cancelled" in send("/clone", b"Clone cancelled")
        (root / "cancel-clone").unlink()
        assert b"Cloned to a new session" in send("/clone", b"Cloned to a new session")
        cloned = session_report()
        def session_id(report):
            # The newest report is painted last; earlier ones may still be on screen.
            return b"ID: " + re.findall(rb"ID: ([^\s\x1b]+)", report)[-1]
        assert session_id(stats) != session_id(cloned)
        assert b"Name: morning" in cloned and b"User: 1" in cloned
        assert b"visible-shell" in send("!printf visible-shell")
        send("!!printf excluded-shell")
        assert b"terminal answer" in send("second question")
        config = (root / "requests").read_text().splitlines()[-1]
        for part in ["first question", "terminal answer", "second question", "visible-shell"]:
            assert part in config, part
        assert "excluded-shell" not in config
        send('/export "snapshots/full conversation.jsonl"')
        exported = [json.loads(line) for line in (root / 'snapshots/full conversation.jsonl').read_text().splitlines()]
        assert exported[0]['type'] == 'session'
        parent = None
        for entry in exported[1:]:
            assert entry['parentId'] == parent
            parent = entry['id']
        assert exported[-1]['message']['role'] == 'assistant'
        assert exported[-1]['message']['responseModel'] == 'physical-model'
        assert exported[-1]['message']['responseId'] == 'chat-id'
        assert b"Cannot export in-memory session to HTML" in send("/export ephemeral.html")
        (root / "cancel-switch").touch()
        assert b"New session cancelled" in send("/new", b"New session cancelled")
        (root / "cancel-switch").unlink()
        assert b"New session" in send("/new", b"New session")
        assert b"Usage: /name <name>" in send("/name")
        assert b"No agent messages to copy yet." in send("/copy")
        send("third question")
        config = (root / "requests").read_text().splitlines()[-1]
        assert "third question" in config and "first question" not in config
        # Reload resources after the session already has history.
        prompts = root / "prompts"
        prompts.mkdir()
        (prompts / "review.md").write_text("Review the new template for $1")
        (root / "AGENTS.md").write_text("reloaded project instructions")
        (root / "settings.json").write_text(json.dumps({"defaultTools": ["grep", "+codemode"],
                                                     "shellCommandPrefix": "export PI_PORT_PREFIX_TEST=reloaded-shell"}))
        (root / "remove-f3").touch()
        (root / "keybindings.json").write_text(json.dumps({"app.message.copy": "f2", "tui.editor.jumpBackward": []}))
        before = (root / "requests").read_bytes()
        assert b"Reloaded" in send("/reload", b"Reloaded")
        assert (root / "requests").read_bytes() == before
        # A broken models.json is reported on reload, not hidden behind "Reloaded".
        (root / "models.json").write_text('{"providers": {bad')
        assert b"models.json error" in send("/reload", b"Reloaded")
        (root / "models.json").unlink()
        fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", 80, 400, 0, 0))
        read_prompt()
        hotkeys = send("/hotkeys", b"Keyboard Shortcuts")
        fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
        read_prompt()
        send("/catalog")
        catalog = json.loads((root / "catalog-result").read_text())
        assert any(c["source"] == "prompt" and c["name"] == "review" for c in catalog)
        assert json.loads((root / "settings-view").read_text())["defaultTools"] == ["grep", "+codemode"]
        assert b"Reclaimed copy key" in hotkeys and b"Complete test command" not in hotkeys
        os.write(master, b"\x18\r")
        read_prompt(b"Usage: /name <name>")

        assert any(b"F2" in line and b"Copy last assistant message" in line for line in hotkeys.splitlines())
        assert any(b"Unbound" in line and b"Jump backward" in line for line in hotkeys.splitlines())
        copy_shortcut(b"\x1bOQ")
        assert (root / "requests").read_bytes() == before
        assert b"reloaded-shell" in send('!!printf "%s" "$PI_PORT_PREFIX_TEST"')
        assert b"\x1b]9;4;" not in send("/review example")
        def last_request():
            config = (root / "requests").read_text().splitlines()[-1]
            return json.loads(json.loads(config.removeprefix("data-binary = ")))
        body = last_request()
        assert "reloaded project instructions" in body["messages"][0]["content"]
        assert body["messages"][-1]["content"][0]["text"] == "Review the new template for example"
        assert any(m["content"] == [{"type": "text", "text": "third question"}] for m in body["messages"])
        # Declared by default; the rarely used ones (scheduled_job, cron_*, classify,
        # save_capability, reload_harness) wait behind load_tools.
        typo_runtime_tools = {
            "subagent",
            "send_message",
            "list_peers",
            "wait_subagent",
            "todo",
            "load_tools",
            "background_shell",
            # The document panel's tool is declared by default too. Leaving it out broke every
            # Unix platform the moment the panel merged, since this compares the exact set.
            "share_document",
        }
        tools_after_reload_1 = {t["function"]["name"] for t in body["tools"]}
        assert typo_runtime_tools <= tools_after_reload_1, tools_after_reload_1
        # Say what was actually declared. A bare assert here reported only `AssertionError`, so a
        # tool added without updating this set broke every Unix platform with nothing to point at.
        file_and_shell_tools = tools_after_reload_1 - typo_runtime_tools
        assert file_and_shell_tools == {"read","edit","write","bash","grep","codemode"}, \
            f"declared by default, beyond the runtime tools: {sorted(file_and_shell_tools)}"
        (root / "settings.json").write_text(json.dumps({"defaultTools": ["read", "+tool_search"]}))
        assert b"Reloaded" in send("/reload", b"Reloaded")
        send("check tools after second reload")
        tools_after_reload_2 = {t["function"]["name"] for t in last_request()["tools"]}
        assert typo_runtime_tools <= tools_after_reload_2, tools_after_reload_2
        assert tools_after_reload_2 - typo_runtime_tools == {"read","edit","write","bash","grep","codemode","tool_search"}
        def import_session(path, keys, expected, missing_cwd_keys=None):
            os.write(master, f'/import "{path}"\r'.encode())
            data = bytearray()
            deadline = time.monotonic() + 5
            while b"Esc cancel" not in data:
                assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], data
                data.extend(os.read(master, 8192))
            assert b"Import session" in data and "→ Yes".encode() in data and b"No" in data, data
            os.write(master, keys)
            if missing_cwd_keys is not None:
                data.clear()
                deadline = time.monotonic() + 5
                while b"Enter choose" not in data:
                    assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], data
                    data.extend(os.read(master, 8192))
                assert b"Session cwd not found" in data and "→ Yes".encode() in data and b"No" in data, data
                os.write(master, missing_cwd_keys)
            return read_prompt(expected)

        # Bare /import imports another harness's history, which needs saved sessions;
        # an empty path still explains the usage.
        assert b"History import needs session storage" in send("/import")
        assert b"Usage: /import" in send('/import ""')
        original = root / "snapshots/full conversation.jsonl"
        before_import = original.read_bytes()
        (root / "cancel-switch").touch()
        import_session(original, b"\r", b"Import cancelled")
        assert list(root.rglob("full conversation.jsonl")) == [original]
        (root / "cancel-switch").unlink()
        import_session(original, b"\x1b", b"Import cancelled")
        import_session(original, b"\x1b[B\r", b"Import cancelled")
        assert list(root.rglob("full conversation.jsonl")) == [original]
        assert session_id(session_report()) != session_id(cloned)
        for filename in ["full conversation.jsonl", "full conversation-1.jsonl"]:
            import_session(original, b"\r", b"Session imported from:")
            report = session_report()
            assert session_id(report) == session_id(cloned)
            assert ("/" + filename).encode() in report
        stored, = root.rglob("full conversation-1.jsonl")
        import_session(stored, b"\r", b"Session imported from:")
        assert len(list(stored.parent.glob("full conversation*.jsonl"))) == 2
        assert original.read_bytes() == before_import
        moved = root / "snapshots/moved workspace.jsonl"
        entries = [json.loads(line) for line in before_import.splitlines()]
        entries[0].update(id="moved-workspace", cwd=str(root / "no longer here"))
        moved.write_text("".join(json.dumps(row) + "\n" for row in entries))
        import_session(moved, b"\r", b"Import cancelled", b"\x1b[B\r")
        assert session_id(session_report()) == session_id(cloned)
        import_session(moved, b"\r", b"Session imported from:", b"\r")
        assert session_id(session_report()) == b"ID: moved-workspace"
        send("!pwd > imported-cwd")
        assert pathlib.Path((root / "imported-cwd").read_text().strip()).resolve() == root.resolve()
        (root / "settings.json").write_text("{")
        (prompts / "review.md").unlink()
        assert b"settings.json" in send("/reload", b"settings.json")
        send("/catalog")
        assert json.loads((root / "settings-view").read_text())["defaultTools"] == ["read", "+tool_search"]
        assert not any(cmd["name"] == "review" for cmd in json.loads((root / "catalog-result").read_text()))
        # The removed template is now a mistyped command: asked about, not sent.
        send("/review removed", b"Did you mean /preview?")
        os.write(master, b"\x03")
        read_prompt()
        send("after removal")
        # The prompt can be ready again before the request is written on a slow machine.
        deadline = time.monotonic() + 30
        while (body := last_request())["messages"][-1]["content"][0]["text"] != "after removal" and time.monotonic() < deadline:
            time.sleep(0.1)
        assert body["messages"][-1]["content"][0]["text"] == "after removal", body["messages"][-1]
        assert "tool_search" in {t["function"]["name"] for t in body["tools"]}
        assert (root / "settings.json").read_text() == "{"
        (root / "settings.json").write_text("{}")
        assert b"New session" in send("/new", b"New session")
        # Nothing has been asked yet, so there is no cache-warming section to wait for.
        report = session_report(b"Total:")
        assert str(stored.parent).encode() in report and b"File: In-memory" not in report
        def trust(keys):
            os.write(master, b"/trust\r")
            data = bytearray()
            deadline = time.monotonic() + 5
            while b"Esc cancel" not in data:
                assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], data
                data.extend(os.read(master, 8192))
            os.write(master, keys)
            return bytes(data), read_prompt()

        trust_file = root / "trust.json"
        cwd = str(root.resolve())
        parent = str(root.resolve().parent)
        trust_file.write_text(json.dumps({cwd: False, "/unrelated": False}))
        before_trust = (root / "requests").read_bytes()
        screen, _ = trust(b"\x1b")
        assert b"Project trust" in screen and b"Saved decision: untrusted" in screen
        assert json.loads(trust_file.read_text()) == {cwd: False, "/unrelated": False}
        _, result = trust(b"k\r")
        assert b"Saved trust decision: trusted" in result
        assert json.loads(trust_file.read_text()) == {parent: True, "/unrelated": False}
        screen, result = trust(b"j\r")
        assert b"inherited from" in screen and b"Saved trust decision: untrusted" in result
        assert json.loads(trust_file.read_text()) == {parent: True, cwd: False, "/unrelated": False}
        assert (root / "requests").read_bytes() == before_trust
        project_config = root / ".pi"
        project_config.mkdir(exist_ok=True)
        (project_config / "SYSTEM.md").write_text("trust-reload-marker")
        assert b"Reloaded" in send("/reload", b"Reloaded")
        before_last = last_request()["messages"][-1]["content"]
        send("test current project decision")
        # The request follows the checkpoint, which may outlast the returning prompt.
        deadline = time.monotonic() + 10
        while last_request()["messages"][-1]["content"] == before_last:
            assert time.monotonic() < deadline
            if select.select([master], [], [], 0.05)[0]: os.read(master, 8192)
        assert "trust-reload-marker" in last_request()["messages"][0]["content"]
        # Typo drops an extension shortcut pressed before the answer is finished, so press F4 until it runs.
        shortcut_model = root / "shortcut-model"
        deadline = time.monotonic() + 30
        pressed = float("-inf")
        while not (shortcut_model.exists() and shortcut_model.read_text()):
            assert time.monotonic() < deadline
            if time.monotonic() - pressed > 2:
                os.write(master, b"\x1bOS")
                pressed = time.monotonic()
            if select.select([master], [], [], 0.05)[0]: os.read(master, 8192)
        os.write(master, b"/finish\r")
        assert drain_wait(proc, 5, master) == 0
        assert json.loads(shortcut_model.read_text()) == [True,"openai/gpt-4o-mini"]
        records = [json.loads(line) for line in (root / "session-events").read_text().splitlines()]
        assert all(r["idle"] for r in records)
        assert all(r.get("name") == r.get("contextName") for r in records)
        assert any(r.get("name") == "morning" for r in records)
        assert [r["event"]["reason"] for r in records[::2]] == [
            "startup", "fork", "new", "reload", "reload", "reload", "resume", "resume", "resume", "resume", "reload", "new", "reload"
        ]
        assert len(records) % 2 == 0, "every session_start needs its shutdown"
        for start, end in zip(records[::2], records[1::2]):
            assert start["id"] == end["id"]
            assert start["event"]["type"] == "session_start"
            assert end["event"]["type"] == "session_shutdown"
        for end, start in zip(records[1:-1:2], records[2::2]):
            assert end["event"]["reason"] == start["event"]["reason"]
            if start["event"]["reason"] != "reload":
                assert start["event"].get("previousSessionFile") == end.get("file")
                assert end["event"].get("targetSessionFile") == start.get("file")
        assert records[-1]["event"]["reason"] == "quit"
        subprocess.run([sys.argv[1], "--no-session", "-p", "test saved project decision"],
                       cwd=temp, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, check=True)
        assert "trust-reload-marker" not in last_request()["messages"][0]["content"]
    finally:
        proc.kill()
        proc.wait()
        os.close(master)
