"""A custom header is the first document component in both terminal modes."""
from pty_helpers import drain_wait

import os
import json
import struct
import time
import select
import pty
import termios
import subprocess
import fcntl
from pathlib import Path
import sys
import tempfile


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
        header=root/"header.mjs"
        header.write_text('''import fs from "node:fs";
export default pi=>{
    const factory=name=>(tui,theme)=>{
        if(!theme.name)throw Error("missing theme");
        let detail=false;
        let mark=0;
        const timer=setInterval(()=>{
            if(fs.existsSync("update") && mark===0){mark++;tui.requestRender();}
            if(name==="long" && fs.existsSync("scroll") && mark===1){mark++;tui.requestRender();}
        },25);
        return {
            setExpanded(value){detail=value;},
            invalidate(){fs.appendFileSync("log",name+" invalidated\\n");},
            render(width){
                const rows=[name+" header "+width+" "+mark+" "+detail];
                if(name==="long") for(let i=1;i<=40;i++)rows.push("header section "+i);
                return rows;
            },
            dispose(){clearInterval(timer);fs.appendFileSync("log",name+" disposed\\n");}
        };
    };
    pi.on("session_start",(_,ctx)=>{ctx.ui.setHeader(factory("first"));ctx.ui.setWidget("guide",["Guide above editor"]);});
    pi.registerCommand("replace",{handler:(_,ctx)=>ctx.ui.setHeader(factory("second"))});
    pi.registerCommand("clear",{handler:(_,ctx)=>ctx.ui.setHeader()});
    pi.registerCommand("long",{handler:(_,ctx)=>ctx.ui.setHeader(factory("long"))});
    pi.registerCommand("last",{handler:(_,ctx)=>ctx.ui.setHeader(factory("last"))});
}''')
        session=root/"transcripts/session.jsonl"
        session.parent.mkdir()
        rows=[dict(type="session",version=3,id="header",cwd=tmp),dict(type="message",id="u",parentId=None,message=dict(role="user",content="saved header test prompt")),dict(type="message",id="a",parentId="u",message=dict(role="assistant",stopReason="stop",content=[dict(type="text",text="restored history here")]))]
        session.write_text("".join(json.dumps(r)+"\n" for r in rows))
        m,s=pty.openpty()
        def size(cols):fcntl.ioctl(s,termios.TIOCSWINSZ,struct.pack("HHHH",30,cols,0,0))
        size(80)
        env=dict(_inherited(),HOME=tmp,PI_CODING_AGENT_DIR=tmp,TERM="xterm-256color")
        p=subprocess.Popen([sys.argv[1],"--offline","--tui-mode",mode,"--session",str(session),"-e",str(header)],cwd=root,env=env,stdin=s,stdout=s,stderr=s)
        buf=bytearray()
        def expect(marker):
            deadline=time.monotonic()+60
            while marker not in buf:
                assert select.select([m],[],[],max(0,deadline-time.monotonic()))[0],(mode,marker,buf[-1600:])
                buf.extend(os.read(m,32768))
            i=buf.index(marker)+len(marker)
            before=bytes(buf[:i]);del buf[:i];return before
        def send(line):os.write(m,line.encode()+b"\r")
        try:
            expect(b"first header 80 0 false")
            expect(b"restored history here")
            expect(b"Guide above editor")
            expect(b"\x1b[7m \x1b[0m")
            os.write(m,b"draft")
            expect(b"draft")
            expect(b"\x1b[?2026l")
            (root/"update").touch()
            segment=expect(b"first header 80 1 false")+expect(b"\x1b[?2026l")
            parts=segment.split(b"\x1b[?2026h")
            assert len(parts)>1 and b"first header 80 1 false" in parts[-1] and b"draft\x1b[7m \x1b[0m" in parts[-1],(mode,segment)
            assert all(b"\x1b[J" not in s.split(b"\x1b[?2026l",1)[-1] for s in parts),(mode,segment)
            size(64)
            expect(b"first header 64 1 false")
            expect(b"draft\x1b[7m \x1b[0m")
            os.write(m,b"\x0f")
            toggle=expect(b"first header 64 1 true")+expect(b"draft\x1b[7m \x1b[0m")
            # Only the last absolute repaint survives on the display.
            assert b"Tool output: expanded" in toggle.rsplit(b"\x1b[1;1H",1)[-1],(mode,toggle[-1200:])
            os.write(m,b"\x03")
            send("/replace")
            expect(b"second header 64")
            expect(b"restored history here")
            send("/clear")
            expect(b"typo ")
            expect(b"restored history here")
            send("/last")
            expect(b"last header 64")
            if mode=="fullscreen":
                send("/long")
                expect(b"header section 40")
                expect(b"Guide above editor")
                os.write(m,b"\x1b[H")
                expect(b"long header 64 1 true")
                expect(b"Guide above editor")
                (root/"scroll").touch()
                expect(b"long header 64 2 true")
                expect(b"Guide above editor")
                os.write(m,b"\x1b[F")
                frame=expect(b"restored history here")
                assert b"long header 64" not in frame and b"header section 40" in frame,frame
                expect(b"Guide above editor")
                expect(b"\x1b[7m \x1b[0m")
            send("/quit")
            ending=bytearray()
            deadline=time.monotonic()+30
            while p.poll() is None and time.monotonic()<deadline:
                if select.select([m],[],[],0.1)[0]:
                    ending.extend(os.read(m,32768))
            assert p.poll()==0,(p.poll(),ending[-1600:])
            log=(root/"log").read_text()
            names=["first","second","last"] + (["long"] if mode=="fullscreen" else [])
            assert "first invalidated" in log and all(log.count(name+" disposed")==1 for name in names),log
        finally:
            if p.poll() is None:p.kill()
            os.close(m);os.close(s)
