"""Drive extension widgets, asynchronous updates, resize and disposal in both terminal modes."""
from pty_helpers import drain_wait

import fcntl
import json
import os
from pathlib import Path
import pty
import select
import struct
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

for mode in ("fullscreen", "regular"):
    with tempfile.TemporaryDirectory() as tmp:
        root=Path(tmp)
        subprocess.run(["git","init","-q","-b","fixture"],cwd=root,check=True)
        (root/"models.json").write_text('{"providers":{"fake":{"apiKey":"fixture","baseUrl":"http://localhost.invalid","models":[{"id":"a"}]}}}')
        (root/"settings.json").write_text('{"enabledModels":["fake/a"]}')
        ext=root/"widgets.mjs"
        ext.write_text("""import fs from "node:fs";
export default pi=>{
    pi.on("session_start",(_e,ctx)=>{
        ctx.ui.setStatus("z", "Second status");
        ctx.ui.setStatus("a", "  First  status ");
        ctx.ui.setWidget("header",["Static above widget"]);
        ctx.ui.setWidget("progress",(tui,theme)=>{
            let phase="A";
            const timer=setInterval(()=>{
                if(phase==="A" && fs.existsSync("advance")){phase="B";tui.requestRender();}
            },20);
            return {
                render(width){return [theme.bold("Below width "+width+" phase "+phase)];},
                invalidate(){}, dispose(){clearInterval(timer);fs.appendFileSync("disposed","progress\\n");}
            };
        },{placement:"belowEditor"});
    });
    pi.registerShortcut("f6",{description:"Replace widget",handler:(_ctx)=>{
        _ctx.ui.setStatus("a",undefined);
        _ctx.ui.setStatus("z","Updated status");
        _ctx.ui.setWidget("progress",Array.from({length:12},(_,i)=>"List row "+i));
        _ctx.ui.setWidget("header",["Moved below widget"],{placement:"belowEditor"});
    }});
    pi.registerShortcut("f8",{description:"Custom footer",handler:(ctx)=>{
        ctx.ui.setFooter((tui,theme,data)=>{
            const unsubscribe=data.onBranchChange(()=>{fs.appendFileSync("branches",data.getGitBranch()+"\\n");tui.requestRender();});
            return {render(width){return ["Footer "+width+" "+data.getGitBranch()+" providers="+data.getAvailableProviderCount(),
                theme.bold("Status "+data.getExtensionStatuses().get("z"))];},
                dispose(){unsubscribe();fs.appendFileSync("footers","disposed\\n");}};
        });
    }});
    pi.registerShortcut("f9",{description:"Restore footer",handler:(ctx)=>ctx.ui.setFooter(undefined)});
    pi.registerShortcut("f7",{description:"Clear widget",handler:(ctx)=>{
        ctx.ui.setWidget("progress",undefined);
        ctx.ui.setWidget("header",(tui)=>({render(){return ["Final below widget"]},dispose(){fs.appendFileSync("disposed","final\\n");}}),{placement:"belowEditor"});
    }});
};""")
        master,slave=pty.openpty()
        def size(height,width):
            fcntl.ioctl(slave,termios.TIOCSWINSZ,struct.pack("HHHH",height,width,0,0))
        size(24,68)
        proc=subprocess.Popen([sys.argv[1],"--tui-mode",mode,"--no-session","-e",str(ext)],
            cwd=root,env=dict(_inherited(),NO_COLOR="1",PI_CODING_AGENT_DIR=tmp),stdin=slave,stdout=slave,stderr=slave)
        pending=bytearray()
        def until(marker):
            end=time.monotonic()+30
            while marker not in pending:
                assert select.select([master],[],[],max(0,end-time.monotonic()))[0],(marker,pending,proc.poll())
                pending.extend(os.read(master,32768))
            cut=pending.index(marker)+len(marker)
            out=bytes(pending[:cut]);del pending[:cut];return out
        try:
            opening=until(b"Below width 68 phase A")
            assert opening.rindex(b"Static above widget")<opening.rindex(b"\x1b[7m \x1b[0m"),opening
            until(b"First status Second status")
            os.write(master,b"draft\x02\x02")
            until(b"dra\x1b[7mf\x1b[0mt")
            (root/"advance").touch()
            update=until(b"Below width 68 phase B")
            assert b"dra\x1b[7mf\x1b[0mt" in update and b"Static above widget" in update,update
            until(b"\r\x1b[4C")
            size(24,56)
            until(b"Below width 56 phase B")
            os.write(master,b"\x1b[17~")
            moved=until(b"Moved below widget")
            assert b"List row 9" in moved and b"List row 10" not in moved and b"... (widget truncated)" in moved
            assert moved.index(b"List row 9")<moved.rindex(b"dra\x1b[7mf\x1b[0mt") and (root/"disposed").read_text()=="progress\n"
            until(b"Updated status")
            os.write(master,b"\x1b[18~")
            until(b"Final below widget")
            os.write(master,b"\x1b[19~")
            until(b"Footer 56 fixture providers=1")
            until(b"Status Updated status")
            size(24,62)
            until(b"Footer 62 fixture providers=1")
            subprocess.run(["git","symbolic-ref","HEAD","refs/heads/second"],cwd=root,check=True)
            until(b"Footer 62 second providers=1")
            assert (root/"branches").read_text()=="second\n"
            os.write(master,b"\x1b[20~")
            until(b"\r\n Updated status")
            assert (root/"footers").read_text()=="disposed\n"
            os.write(master,b"!")
            until(b"dra!\x1b[7mf\x1b[0mt")
            os.write(master,b"\x03/quit\r")
            assert drain_wait(proc, 10, master) == 0
            assert (root/"disposed").read_text()=="progress\nfinal\n"
        finally:
            proc.kill();proc.wait();os.close(slave);os.close(master)
