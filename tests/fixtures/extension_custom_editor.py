"""Replace and restore the focused extension editor in both terminal modes."""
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

PLUGIN = r'''
import fs from "node:fs";
import {CURSOR_MARKER} from "@earendil-works/pi-tui";
import {CustomEditor} from "@earendil-works/pi-coding-agent";
export default pi=>{
    let installed;
    function factory(tui,theme,kb){
        if(typeof theme.borderColor!=="function" || !kb.matches("\r","tui.input.submit"))throw Error("invalid editor context");
        return new class extends CustomEditor {
            handleInput(data){
                if(data==="@"){this.setText(this.getText()+"REPLACED");return;}
                super.handleInput(data);
            }
            render(width){return ["custom-draft["+this.getText()+"]",...super.render(width)];}
        }(tui,theme,kb);
    }
    pi.on("session_start",()=>fs.writeFileSync("ready","1"));
    pi.registerShortcut("f6",{handler:async ctx=>{
        if(!installed){
            if(ctx.ui.getEditorComponent()!==undefined)throw Error("unexpected active editor");
            ctx.ui.setEditorComponent(factory);
            installed=true;
            if(ctx.ui.getEditorComponent()!==factory)throw Error("factory identity lost");
        }else{
            ctx.ui.setEditorComponent(undefined);
            installed=false;
            if(ctx.ui.getEditorComponent()!==undefined)throw Error("editor factory still installed");
        }
        fs.writeFileSync("snapshot-next",JSON.stringify([installed,ctx.ui.getEditorText()]));
        fs.renameSync("snapshot-next","snapshot");
    }});
    pi.registerCommand("plain",{handler:async(_,ctx)=>{
        ctx.ui.setEditorComponent(()=>({
            text:"",getText(){return this.text;},setText(text){this.text=text;},
            render(){return ["plain-draft["+this.text+CURSOR_MARKER+"]"];},invalidate(){},
            handleInput(data){if(data==="\r")this.onSubmit("/probe plain-"+this.text);
                else if(data==="\x1b"){ctx.ui.setEditorComponent(undefined);fs.writeFileSync("plain-closed","1");}
                else{this.text+=data.toUpperCase();this.onChange(this.text);}}
        }));
    }});
    pi.registerCommand("probe",{handler:async args=>fs.writeFileSync("answer",args)});
};
'''
for mode in ["regular","fullscreen"]:
    with tempfile.TemporaryDirectory() as tmp:
        root=Path(tmp)
        (root/"editor.mjs").write_text(PLUGIN)
        env=dict(_inherited(),HOME=tmp,PI_CODING_AGENT_DIR=tmp)
        master,slave=pty.openpty()
        proc=subprocess.Popen([sys.argv[1],"--offline","--no-session","--tui-mode",mode,"-e",str(root/"editor.mjs")],
                              cwd=root,env=env,stdin=slave,stdout=slave,stderr=slave)
        os.close(slave)
        screen=bytearray()
        def wait(test):
            deadline=time.monotonic()+90
            while not test():
                if time.monotonic()>deadline or proc.poll() is not None:
                    raise AssertionError((mode,proc.poll(),bytes(screen[-2000:])))
                if select.select([master],[],[],.05)[0]:screen.extend(os.read(master,65536))
        def snapshot():
            path=root/"snapshot"
            return json.loads(path.read_text()) if path.exists() and path.stat().st_size else None
        try:
            wait(lambda:(root/"ready").exists())
            os.write(master,b"/probe original\x1b[17~")
            wait(lambda:snapshot()==[True,"/probe original"])
            wait(lambda:b"custom-draft[/probe original]" in screen)
            os.write(master,b"@!!\x7f")
            wait(lambda:b"custom-draft[/probe originalREPLACED!]" in screen)
            os.write(master,b"\x1b[17~")
            wait(lambda:snapshot()==[False,"/probe originalREPLACED!"])
            os.write(master,b"@\r")
            wait(lambda:(root/"answer").exists())
            assert (root/"answer").read_text()=="originalREPLACED!@"
            os.write(master,b"/plain\r")
            wait(lambda:b"plain-draft[]" in screen)
            os.write(master,b"ab\r")
            wait(lambda:(root/"answer").read_text()=="plain-AB")
            # While /probe still ends, Escape stops it and does not reach the editor: press it again.
            pressed=float("-inf")
            def closed():
                global pressed
                if (root/"plain-closed").exists():return True
                if time.monotonic()-pressed>2:
                    os.write(master,b"\x1b")
                    pressed=time.monotonic()
                return False
            wait(closed)
            os.write(master,b"/quit\r")
            assert drain_wait(proc, 30, master) == 0
        finally:
            proc.kill();proc.wait();os.close(master)
