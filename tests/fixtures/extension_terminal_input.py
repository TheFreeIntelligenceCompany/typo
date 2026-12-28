"""Route extension terminal input through the inline and fullscreen editors."""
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

for mode in ["regular","fullscreen"]:
    with tempfile.TemporaryDirectory() as tmp:
        root=Path(tmp)
        plugin=root/"input.cjs"
        plugin.write_text('''const fs=require("node:fs");
module.exports = pi => {
    pi.on("session_start",(_,ctx)=>{
        let gen=fs.existsSync("starts") ? fs.readFileSync("starts","utf8").trim().split(/\\n/).length+1 : 1;
        let record=data=>fs.appendFileSync("inputs",JSON.stringify([gen,data])+"\\n");
        let stop=ctx.ui.onTerminalInput(data=>{
            record(data);
            if(data==="A")return {data:"transformed"};
            if(data==="Z")return {consume:true};
            if(data==="U"){stop();return {consume:true};}
            if(data==="\\x1b[200~ΩPaste\\x1b[201~")return {data:"pasted"};
            if(data==="\\x1b[15~")return {data:"fkey"};
        });
        ctx.ui.onTerminalInput(data=>{
            if(data==="#")return {data:"g"+gen};
            if(data==="transformed")return {data:"ok"};
            if(data==="Ω")return {data:"u"};
        });
        fs.appendFileSync("starts",gen+"\\n");
    });
    pi.registerCommand("dialog",{handler:async(_,ctx)=>{
        const result=await ctx.ui.input("Listener fixture dialog","value");
        fs.writeFileSync("dialog-result.tmp",JSON.stringify(result));
        fs.renameSync("dialog-result.tmp","dialog-result");
    }});
    pi.registerCommand("probe",{description:"Collect argument",handler:async(args)=>{
        fs.appendFileSync("answers",JSON.stringify(args)+"\\n");
    }});
};''')
        env=dict(_inherited(),HOME=tmp,PI_CODING_AGENT_DIR=tmp)
        for k in list(env):
            if k.endswith("API_KEY") or k.endswith("AUTH_TOKEN"):env.pop(k,None)
        master,slave=pty.openpty()
        proc=subprocess.Popen([sys.argv[1],"--offline","--tui-mode",mode,"--no-session","-e",str(plugin)],cwd=root,env=env,stdin=slave,stdout=slave,stderr=slave)
        os.close(slave)
        def wait_for(test):
            end=time.monotonic()+100;screen=bytearray()
            while not test():
                if time.monotonic()>end or proc.poll() is not None:
                    raise AssertionError((mode,proc.poll(),bytes(screen[-1200:]),(root/"answers").read_text() if (root/"answers").exists() else ""))
                if select.select([master],[],[],.05)[0]:screen.extend(os.read(master,65536))
        def count(file,n):
            p=root/file;wait_for(lambda:p.exists() and len(p.read_text().splitlines())>=n)
        try:
            count("starts",1)
            os.write(master,"/probe AZΩ\x1b[200~ΩPaste\x1b[201~\x1b[15~\r".encode())
            count("answers",1)
            assert json.loads((root/"answers").read_text().splitlines()[0])=="okupastedfkey"
            os.write(master,b"/dialog\r")
            screen=bytearray()
            def dialog_ready():
                if select.select([master],[],[],.05)[0]:screen.extend(os.read(master,65536))
                return b"Listener fixture dialog" in screen
            deadline=time.monotonic()+60
            while not dialog_ready():assert time.monotonic()<deadline,bytes(screen[-500:])
            os.write(master,b"AZ\r")
            wait_for(lambda:(root/"dialog-result").exists())
            assert json.loads((root/"dialog-result").read_text())=="ok"
            os.write(master,b"/probe UAA\r")
            count("answers",2)
            assert json.loads((root/"answers").read_text().splitlines()[1])=="AA"
            os.write(master,b"/new\r")
            count("starts",2)
            # Finish the keyboard and color queries before testing unsolicited OSC input.
            os.write(master, b"\x1b[?1;2c\x1b[?1;2c")
            os.write(master,b"/probe A#\x1b]11;test\x07\r")
            count("answers",3)
            assert json.loads((root/"answers").read_text().splitlines()[2])=="okg2",(mode,(root/"answers").read_text())
            entries=[json.loads(l) for l in (root/"inputs").read_text().splitlines()]
            assert [2,"\x1b]11;test\x07"] in entries
            assert [1,"\x1b[200~ΩPaste\x1b[201~"] in entries and [1,"\x1b[15~"] in entries
            os.write(master,b"/quit\r");assert drain_wait(proc, 30, master) == 0
        finally:
            proc.kill();proc.wait();os.close(master)
