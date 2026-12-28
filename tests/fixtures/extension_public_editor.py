"""Drive the real Rust TUI through a subclass of the public Editor component.

Unlike extension_custom_editor.py, this factory keeps ordinary editing input in
the JavaScript Editor: the Rust loop must send each keystroke to it, read the
updated text, and render its lines.  Only the host-owned F6 application
shortcut is handed back to the native key table so the fixture can uninstall.
"""
import json
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import tempfile
import time

from pty_helpers import drain_wait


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

PLUGIN = r'''
import fs from "node:fs";
import {Editor, getKeybindings} from "@earendil-works/pi-tui";
const nativeEditorInput=Symbol.for("typo.native-editor-input");
export default pi=>{
    let installed;
    function factory(tui,theme){
        if(typeof theme.borderColor!=="function" || !theme.selectList)throw Error("invalid editor theme");
        if(!getKeybindings().getKeys("tui.input.submit").includes("enter"))throw Error("invalid editor bindings");
        return new class extends Editor {
            handleInput(data){
                // F6 is an application shortcut owned by the host table, not
                // editing input.  Every other key stays in this JS editor.
                if(data==="\x1b[17~"){
                    this[nativeEditorInput]=true;
                    return;
                }
                super.handleInput(data);
            }
            render(width){return ["public-draft["+this.getText()+"]",...super.render(width)];}
        }(tui,theme);
    }
    pi.on("session_start",()=>fs.writeFileSync("ready","1"));
    pi.registerShortcut("f6",{handler:async ctx=>{
        if(!installed){
            if(ctx.ui.getEditorComponent()!==undefined)throw Error("unexpected active editor");
            ctx.ui.setEditorComponent(factory);
            installed=true;
            if(ctx.ui.getEditorComponent()!==factory)throw Error("factory identity lost");
            fs.writeFileSync("installed","1");
        }else{
            fs.writeFileSync("snapshot-next",JSON.stringify(ctx.ui.getEditorText()));
            fs.renameSync("snapshot-next","snapshot");
            ctx.ui.setEditorComponent(undefined);
            installed=false;
            fs.writeFileSync("removed","1");
        }
    }});
};
'''


def main(binary):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        (root / "editor.mjs").write_text(PLUGIN)
        env = dict(_inherited(), HOME=tmp, PI_CODING_AGENT_DIR=tmp)
        master, slave = pty.openpty()
        proc = subprocess.Popen(
            [binary, "--offline", "--no-session", "-e", str(root / "editor.mjs")],
            cwd=root, env=env, stdin=slave, stdout=slave, stderr=slave)
        os.close(slave)
        screen = bytearray()

        def wait(test):
            deadline = time.monotonic() + 90
            while not test():
                if time.monotonic() > deadline or proc.poll() is not None:
                    raise AssertionError((proc.poll(), bytes(screen[-3000:])))
                if select.select([master], [], [], .05)[0]:
                    screen.extend(os.read(master, 65536))

        try:
            wait(lambda: (root / "ready").exists())
            os.write(master, b"\x1b[17~")  # F6 installs the public Editor subclass
            wait(lambda: (root / "installed").exists())
            wait(lambda: b"public-draft[]" in screen)

            # The JavaScript Editor owns these edits; none are delegated to Rust.
            os.write(master, b"abc")
            wait(lambda: b"public-draft[abc]" in screen)
            os.write(master, b"\x1b[D\x7f")  # left, backspace
            wait(lambda: b"public-draft[ac]" in screen)
            os.write(master, b"\x05\x15")  # Ctrl+E end of line, Ctrl+U delete to start
            wait(lambda: b"public-draft[]" in screen)
            os.write(master, b"one two")
            wait(lambda: b"public-draft[one two]" in screen)
            os.write(master, b"\x17")  # Ctrl+W delete word backward
            wait(lambda: b"public-draft[one ]" in screen)

            os.write(master, b"\x1b[17~")  # F6 restores the native editor
            wait(lambda: (root / "removed").exists())
            snapshot = json.loads((root / "snapshot").read_text())
            assert snapshot == "one ", snapshot

            os.write(master, b"\x05\x15/quit\r")
            assert drain_wait(proc, 30, master) == 0
        finally:
            proc.kill()
            proc.wait()
            os.close(master)


if __name__ == "__main__":
    main(sys.argv[1])
