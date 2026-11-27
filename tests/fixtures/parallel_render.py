"""Verify two extension tool renderers can update concurrently in fullscreen."""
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

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    (root / "extension.mjs").write_text('''import fs from "node:fs";
import {Text} from "@earendil-works/pi-tui";
export default pi => pi.registerTool({
 name:"probe", label:"Probe", description:"Test rendering", parameters:{type:"object",properties:{}},
 renderCall(args, theme, ctx) { return new Text("call:"+ctx.toolCallId,0,0); },
 renderResult(result, options) { return new Text((options.isPartial?"partial:":"done:")+result.content[0].text,0,0); },
 async execute(id,args,signal,update) {
   update({content:[{type:"text",text:id}]});
   if (id === "slow") while (!fs.existsSync("release")) await new Promise(r=>setTimeout(r,10));
   return {content:[{type:"text",text:id}],details:{}};
 }
});''')
    (root / "curl").write_text(f'''#!{sys.executable}
import json,sys
from pathlib import Path
sys.stdin.read()
if not Path("sent").exists():
 Path("sent").touch()
 calls=[dict(index=i,id=id,type="function",function=dict(name="probe",arguments="{{}}")) for i,id in enumerate(["slow","fast"])]
 delta=dict(tool_calls=calls); reason="tool_calls"
else:
 delta=dict(content="finished response"); reason="stop"
print("data: "+json.dumps(dict(choices=[dict(delta=delta,finish_reason=reason)]))+"\\n")
''')
    (root / "curl").chmod(0o700)
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 100, 0, 0))
    proc = subprocess.Popen([sys.argv[1], "--tui-mode", "fullscreen", "--no-session", "-e", str(root / "extension.mjs")],
        cwd=root, env=dict(os.environ, TERM="xterm-256color", NO_COLOR="1", PI_CODING_AGENT_DIR=tmp,
                           OPENROUTER_API_KEY="fixture", PI_OFFLINE="1", PATH=tmp+os.pathsep+os.environ["PATH"]),
        stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)
    output = bytearray()
    def wait_for(marker):
        deadline = time.monotonic() + 20
        while marker not in output:
            assert select.select([master], [], [], max(0, deadline-time.monotonic()))[0], (marker, output, proc.poll())
            output.extend(os.read(master, 32768))
    try:
        wait_for(b"> ")
        os.write(master, b"run tools\r")
        wait_for(b"done:fast")
        assert b"call:slow" in output and b"partial:slow" in output and b"call:fast" in output, output
        (root / "release").touch()
        wait_for(b"done:slow")
        wait_for(b"finished response")
    finally:
        proc.kill()
        proc.wait(timeout=5)
        os.close(master)
