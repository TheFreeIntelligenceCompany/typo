"""Exercise extension component input, overlay layout, resize and disposal."""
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

PLUGIN = r'''
const fs=require("node:fs");
module.exports=pi=>{
    pi.on("session_start",()=>fs.writeFileSync("ready","1"));
    pi.registerCommand("capture",{handler:async(args)=>fs.writeFileSync("capture",args)});
    pi.registerCommand("pass",{handler:async(_,ctx)=>{
        const result=await ctx.ui.custom((tui,theme,kb,done)=>{
            const timer=setInterval(()=>{if(fs.existsSync("finish-pass"))done(42);},50);
            return {render:()=>["pass-through-active"],handleInput(){throw Error("unfocused component received input");},
                dispose(){clearInterval(timer);}};
        },{overlay:true,overlayOptions:{nonCapturing:true},onHandle(handle){if(handle.isFocused())throw Error("unexpected focus");}});
        fs.writeFileSync("pass-result",String(result));
    }});
    pi.registerCommand("view",{handler:async(args,ctx)=>{
        let disposed=0, keys=[], handle, resizes=0;
        const result=await ctx.ui.custom(async(tui,theme,kb,done)=>{
            await Promise.resolve();
            let label="component-ready";
            const timer=setTimeout(()=>{label="component-updated";tui.requestRender();},150);
            return {focused:false,render(width){return [label+" "+width];},
                invalidate(){resizes++;},
                handleInput(data){
                    if(kb.matches(data,"tui.select.confirm")) done({keys,resizes,focused:this.focused,bounds:handle?.getBounds()});
                    else keys.push(data);
                },
                dispose(){clearTimeout(timer);disposed++;}
            };
        },args==="overlay" ? {overlay:true,overlayOptions:()=>({width:"50%",anchor:"bottom-right"}),onHandle(h){handle=h;h.setHidden(true);setTimeout(()=>{h.setHidden(false);h.focus();},60);}} : {});
        fs.writeFileSync(args,JSON.stringify({result,disposed}));
        ctx.ui.notify("component-finished-"+args,"info");
    }});
};
'''

for mode in ["regular", "fullscreen"]:
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        (root / "custom.cjs").write_text(PLUGIN)
        env = dict(_inherited(), HOME=tmp, PI_CODING_AGENT_DIR=tmp)
        master, slave = pty.openpty()
        def resize(width):
            fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", 28, width, 0, 0))
        resize(100)
        proc = subprocess.Popen([sys.argv[1], "--offline", "--tui-mode", mode, "--no-session", "-e", "./custom.cjs"],
            cwd=tmp, env=env, stdin=slave, stdout=slave, stderr=slave)
        os.close(slave)
        screen = bytearray()
        def wait(condition):
            deadline=time.monotonic()+90
            while not condition():
                if time.monotonic()>deadline or proc.poll() is not None:
                    raise AssertionError((mode, bytes(screen[-2500:]), proc.poll()))
                if select.select([master], [], [], .05)[0]:
                    screen.extend(os.read(master,65536))
        try:
            wait(lambda:(root / "ready").exists())
            wait(lambda:b"\x1b[7m \x1b[0m" in screen)
            for style in ["editor", "overlay"]:
                resize(100)
                screen.clear()
                os.write(master,("/view "+style+"\r").encode())
                width=50 if style=="overlay" else 100
                wait(lambda:("component-updated "+str(width)).encode() in screen)
                resize(96)
                width=48 if style=="overlay" else 96
                wait(lambda:("component-updated "+str(width)).encode() in screen)
                os.write(master,"Ω\x1b[A\x1b[200~paste\x1b[201~\r".encode())
                wait(lambda:(root / style).exists() and (root / style).stat().st_size)
                reply=json.loads((root / style).read_text())
                assert reply["disposed"]==1 and reply["result"]["focused"], reply
                assert reply["result"]["resizes"]>=1,reply
                assert reply["result"]["keys"]==["Ω","\x1b[A","\x1b[200~paste\x1b[201~"],reply
                if style=="overlay":
                    assert reply["result"]["bounds"]==dict(row=27,col=48,width=48,height=1),reply
                marker=("component-finished-"+style).encode()
                wait(lambda:marker in screen and b"\x1b[7m \x1b[0m" in screen[screen.index(marker)+len(marker):])
            screen.clear()
            os.write(master,b"/pass\r")
            wait(lambda:b"pass-through-active" in screen)
            os.write(master,b"/capture queued\r")
            (root / "finish-pass").touch()
            wait(lambda:(root / "capture").exists())
            assert (root / "capture").read_text()=="queued"
            assert (root / "pass-result").read_text()=="42"
            os.write(master,b"/quit\r")
            assert drain_wait(proc, 30, master) == 0
        finally:
            proc.kill()
            proc.wait()
            os.close(master)
