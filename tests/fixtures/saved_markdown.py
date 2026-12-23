"""Terminal-only rendering of CommonMark without rewriting the saved session."""
import fcntl
import json
import os
from pathlib import Path
import pty
import re
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "reference"))
from pty_cells import Screen

assistant = """# Title

### Smaller

Read **bold**, *italic*, and `a*b`.

9. item
   - [x] nested
10. final

> quoted

~~~rust
let value = "**literal**";
~~~

| Name | Count |
| --- | --- |
| 界 | 3 |

[guide](https://example.org/guide)
"""
width_probe="w"*64
assistant=assistant.replace("[guide]",width_probe+"\n\n[guide]")
for mode in ("regular","fullscreen"):
    with tempfile.TemporaryDirectory() as tmp:
        root=Path(tmp)
        settings={"quietStartup":True,"theme":"dark"}
        if mode=="regular": settings["outputPad"]=0
        pad=settings.get("outputPad",1)
        (root/"settings.json").write_text(json.dumps(settings))
        plugin=root/"measure.mjs"
        plugin.write_text(r'''import fs from "node:fs";
        export default pi=>{
            pi.registerMarkdownTransformer((text,ctx)=>{
                fs.appendFileSync("widths",JSON.stringify(ctx)+"\n");
                return text;
            });
            pi.on("session_start",(_,ctx)=>ctx.ui.setWidget("dimensions",tui=>{
                fs.writeFileSync("dimensions",JSON.stringify([tui.terminal.columns,tui.terminal.rows]));
                return {render:()=>[],invalidate(){}};
            }));
        };''')
        session=root/"transcripts/saved.jsonl"
        session.parent.mkdir()
        entries=[dict(type="session",version=3,id="markdown",cwd=tmp),
                 dict(type="message",id="u",parentId=None,message=dict(role="user",content="**literal user**")),
                 dict(type="message",id="a",parentId="u",message=dict(role="assistant",stopReason="stop",content=[dict(type="thinking",thinking="width check"),dict(type="text",text=assistant)]))]
        session.write_text("".join(json.dumps(r)+"\n" for r in entries))
        m,s=pty.openpty()
        # A PTY can initially report zero dimensions. An established window wins over the environment.
        rows,columns=(0,0) if mode=="regular" else (40,65)
        fcntl.ioctl(s,termios.TIOCSWINSZ,struct.pack("HHHH",rows,columns,0,0))
        env=dict(HOME=tmp,PI_CODING_AGENT_DIR=tmp,TERM="xterm-256color",COLORTERM="truecolor",PATH=os.environ["PATH"])
        env.update(COLUMNS="65" if mode=="regular" else "37",LINES="40" if mode=="regular" else "9")
        if mode=="fullscreen":env["TERM_PROGRAM"]="WezTerm"
        proc=subprocess.Popen([sys.argv[1],"--offline","--tui-mode",mode,"-e",str(plugin),"--session",str(session)],cwd=tmp,env=env,stdin=s,stdout=s,stderr=s)
        def read(marker):
            data=bytearray()
            deadline=time.monotonic()+60
            while marker not in data:
                assert select.select([m],[],[],max(0,deadline-time.monotonic()))[0],(mode,marker,data[-1200:])
                data.extend(os.read(m,32768))
            return bytes(data)
        try:
            output=read(b"example.org/guide")
            if b"\x1b[7m \x1b[0m" not in output.split(b"example.org/guide",1)[1]: output+=read(b"\x1b[7m \x1b[0m")
            assert b"\x1b[38;2;205;154;34m" in output and b"\x1b[4mTitle" in output,output
            assert b"\x1b[1mbold" in output and b"\x1b[3mitalic" in output,output
            plain=re.sub(rb"\x1b\]8;;[^\x1b]*\x1b\\|\x1b\[[0-9;:]*m",b"",output).replace(b"\r",b"")
            if mode == "fullscreen":
                screen = Screen(columns, rows)
                screen.feed(output)
                plain = ("\n" + "\n".join(row["text"] for row in screen.snapshot()) + "\n").encode()
            for text in ["literal user","Title","Smaller","Read bold, italic, and a*b.","9. item","  - [x] nested","10. final","│ quoted","┌──────┬───────┐","│ Name │ Count │","│ 界   │ 3     │",' '*pad+'let value = "**literal**";']:
                assert text.encode() in plain,(text,plain)
            for line in ("width check","Title","Read bold, italic, and a*b."):
                # Reasoning carries a bar down its side.
                start=" │" if line=="width check" else ""
                assert ("\n"+start+" "*pad+line+"\n").encode() in plain,(mode,line,plain)
            wrapped_width=(" "+width_probe[:63]+"\n "+width_probe[63:]) if pad else width_probe
            assert ("\n"+wrapped_width+"\n").encode() in plain,(mode,plain)
            assert json.loads((root/"dimensions").read_text())==[65,40],mode
            contexts=[json.loads(line) for line in (root/"widths").read_text().splitlines()]
            assert {c["messageType"] for c in contexts}=={"user","assistant-thinking","assistant"},contexts
            # Reasoning is two columns narrower: its bar.
            assert all(c["availableWidth"]==65-2*pad-2*(c["messageType"]=="assistant-thinking") and c["isStreaming"] is False for c in contexts),contexts
            if mode=="fullscreen":
                assert b"\x1b]8;;https://example.org/guide\x1b\\" in output
                assert b"guide (https:" not in plain
            else:
                assert b"guide (https://example.org/guide)" in plain
            os.write(m,b"/quit\r")
            deadline=time.monotonic()+20
            while proc.poll() is None and time.monotonic()<deadline:
                if select.select([m],[],[],0.1)[0]: os.read(m,32768)
            assert proc.poll()==0,mode
            assert json.loads(session.read_text().splitlines()[2])["message"]["content"][1]["text"]==assistant
        finally:
            if proc.poll() is None:proc.kill()
            os.close(m);os.close(s)
