"""Drive extension selectors through both terminal modes, including asynchronous dismissal."""
from pty_helpers import drain_wait

import json
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import tempfile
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

for mode in ("regular", "fullscreen"):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        (root / ".pi" / "prompts").mkdir(parents=True)
        external = root / "edit.sh"
        external.write_text(
            "#!/bin/sh\nprintf 'editor input ready\\n'\n"
            "IFS= read -r line || exit 1\nprintf '%s' \"$line\" > \"$1\"\n"
            "printf 'editor input done\\n'\n"
        )
        external.chmod(0o700)
        (root / "settings.json").write_text(json.dumps({"externalEditor":str(external),"defaultProvider":"fixture","defaultModel":"a","enabledModels":["fixture/a","fixture/b"]}))
        (root / "models.json").write_text(json.dumps({"providers":{"fixture":{"apiKey":"test",
            "baseUrl":"https://example.invalid","models":[{"id":"a"},{"id":"b"}]}}}))
        extension = root / "dialog.cjs"
        extension.write_text("""const fs=require("node:fs");
module.exports = pi => {
    pi.on("project_trust", async (event,ctx) => {
        const yes = await ctx.ui.confirm("Extension project approval", "Load this workspace?");
        fs.writeFileSync("trust-answer", JSON.stringify([ctx.mode,ctx.hasUI,yes]));
        return {trusted:yes ? "yes" : "no"};
    });
    pi.registerCommand("draft",{handler:(_,ctx)=>{
        ctx.ui.setEditorText("leftRIGHT");
        ctx.ui.pasteToEditor("x".repeat(1010));
        fs.writeFileSync("expanded",ctx.ui.getEditorText());
    }});
    pi.on("model_select",(_,ctx)=>{
        const original=ctx.ui.getEditorText();
        ctx.ui.pasteToEditor("/file");
        fs.writeFileSync("cursor",JSON.stringify([original,ctx.ui.getEditorText()]));
    });
    pi.on("input",(event,ctx)=>{
        fs.writeFileSync("submitted",event.text);
        ctx.ui.notify("Draft submitted");
        return {action:"handled"};
    });
    pi.registerCommand("decide", {handler: async (_,ctx)=>{
    const yes=await ctx.ui.confirm("Proceed?", "Use this session");
    const no=await ctx.ui.confirm("Second confirmation", "Choose No");
    const choice=await ctx.ui.select("Choose fruit", ["apple","pear","orange"]);
    const escape=await ctx.ui.select("Cancel selection", ["first"]);
    const timeout=await ctx.ui.confirm("Timed prompt", "", {timeout:300});
    const controller=new AbortController();
    setTimeout(()=>controller.abort(),300);
    const aborted=await ctx.ui.select("Interrupted prompt", ["first"], {signal:controller.signal});
    const text=await ctx.ui.input("Enter label","example");
    const empty=await ctx.ui.input("Empty label","placeholder");
    const expired=await ctx.ui.input("Timed label",undefined,{timeout:300});
    const signal=new AbortController();
    setTimeout(()=>signal.abort(),300);
    const interrupted=await ctx.ui.input("Interrupted label",undefined,{signal:signal.signal});
    const doc=await ctx.ui.editor("Edit notes","prefilled");
    const discarded=await ctx.ui.editor("Discard notes","editable");
    const edited=await ctx.ui.editor("External edit","original");
    fs.writeFileSync("answers",JSON.stringify([yes,no,choice,escape,timeout,aborted,text,empty,expired,interrupted,doc,discarded,edited]));
    ctx.ui.notify("Dialogs finished");
}});
};
""")
        master, slave = pty.openpty()
        proc = subprocess.Popen([sys.argv[1], "--no-session", "--tui-mode", mode, "-e", extension],
                                cwd=root, env=dict(_inherited(), HOME=folder, PI_CODING_AGENT_DIR=folder),
                                stdin=slave, stdout=slave, stderr=slave)
        os.close(slave)
        pending = bytearray()

        def expect(marker, timeout=10):
            deadline = time.monotonic() + timeout
            while marker not in pending:
                assert select.select([master], [], [], max(0, deadline-time.monotonic()))[0], (marker, pending)
                pending.extend(os.read(master, 16384))
            stop = pending.index(marker) + len(marker)
            del pending[:stop]

        try:
            expect(b"Load this workspace?", timeout=30)
            os.write(master,b"\r")
            expect(b"\x1b[7m \x1b[0m")
            assert json.loads((root / "trust-answer").read_text()) == ["tui", True, True]
            os.write(master,b"/decide\r")
            expect(b"Use this session")
            os.write(master,b"\r")
            expect(b"Choose No")
            os.write(master,b"j\r")
            expect(b"Choose fruit")
            os.write(master,b"\x1b[B\r")
            expect(b"Cancel selection")
            os.write(master,b"\x1b")
            expect(b"Timed prompt")
            expect(b"s) ")  # the countdown beside the title
            expect(b"Interrupted prompt")
            expect(b"Enter label")
            os.write(master, "  café".encode()+b"\x1b[200~a\nb\x1b[201~  \r")
            expect(b"Empty label")
            os.write(master,b"\r")
            expect(b"Timed label")
            expect(b"Interrupted label")
            expect(b"Edit notes")
            os.write(master,b"\x1b[13;2uadded!\x1b[D?\r")
            expect(b"Discard notes")
            os.write(master,b"ignored\x03")
            expect(b"External edit")
            os.write(master,b"\x07")
            expect(b"editor input ready")
            os.write(master,b"external result\r")
            expect(b"editor input done")
            expect(b"external result")
            os.write(master,b"\r")
            expect(b"Dialogs finished")
            assert json.loads((root / "answers").read_text()) == [True, False, "pear", None, False, None, "  caféab  ", "", None, None, "prefilled\nadded?!", None, "external result"]
            os.write(master,b"/draft\r")
            expect(b"[paste #1")
            assert (root / "expanded").read_text() == "leftRIGHT" + "x"*1010
            assert not (root / "submitted").exists()
            # Undo the paste, put the cursor between the words, then switch models.
            os.write(master,b"\x1f"+b"\x1b[D"*5+b"\x10")
            expect(b"left /file\x1b[7mR\x1b[0mIGHT")
            assert json.loads((root / "cursor").read_text()) == ["leftRIGHT","left /fileRIGHT"]
            os.write(master,b"*\r")
            expect(b"Draft submitted")
            assert (root / "submitted").read_text() == "left /file*RIGHT"
            os.write(master,b"/quit\r")
            assert drain_wait(proc, 5, master) == 0
        finally:
            proc.kill()
            proc.wait()
            os.close(master)
