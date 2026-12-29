"""Drive working animation, provider-stream ownership of stdout, and modal suppression."""
from pty_helpers import drain_wait

import fcntl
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

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "reference"))
from pty_cells import Screen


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

plugin = r'''import fs from "node:fs";
import {createAssistantMessageEventStream} from "@earendil-works/pi-ai";
const wait=async(name)=>{while(!fs.existsSync(name))await new Promise(r=>setTimeout(r,10));};
export default pi=>{
    let ui;
    pi.on("session_start",(_,ctx)=>{
        ui=ctx.ui;
        ui.setWorkingMessage("Contacting fixture");
        ui.setWorkingIndicator({frames:["[A]","[B]"],intervalMs:35});
    });
    pi.on("message_start",async(event,ctx)=>{
        if(event.message.role!=="user")return;
        await wait("dialog");
        await ctx.ui.input("Modal owns the screen","type here");
        await wait("hide");
        if(fs.existsSync("embedded-test")){
            ctx.ui.setEditorComponent(()=>({
                embedWorkingStatus:true,
                getText(){return "";},setText(){},render(){return ["replacement editor"];},
                setWorkingStatusIndicator(status){
                    if(status){
                        if(status.kind!=="working" || !status.renderInBorder(60).includes("Contacting fixture"))return;
                        fs.writeFileSync("embedded-ready",status.renderSpinnerInBorder(60));
                    }else fs.writeFileSync("embedded-cleared","");
                }
            }));
            await wait("embedded-ready");
        }
        ui.setWorkingVisible(false);
        ctx.ui.notify("Indicator hidden");
        await wait("resume");
        if(fs.existsSync("embedded-test")){
            await wait("embedded-cleared");
            ctx.ui.setEditorComponent();
        }
        ui.setWorkingIndicator({frames:[]});
        ui.setWorkingMessage("Message only");
        ui.setWorkingVisible(true);
        await wait("default");
        ui.setWorkingMessage();
        ui.setWorkingIndicator();
        await wait("stream");
    });
    pi.registerProvider("fixture",{api:"working-fixture",baseUrl:"fixture://local",apiKey:"fixture-key",
        models:[{id:"demo",name:"Demo",reasoning:false,input:["text"],contextWindow:8192,maxTokens:128,
                 cost:{input:0,output:0,cacheRead:0,cacheWrite:0}}],
        streamSimple(model){
            const stream=createAssistantMessageEventStream();
            const block={type:"text",text:""};
            const msg={role:"assistant",content:[block],model:model.id,api:model.api,provider:model.provider,
                timestamp:Date.now(),stopReason:"stop",usage:{input:1,output:1,cacheRead:0,cacheWrite:0,totalTokens:2,cost:{input:0,output:0,cacheRead:0,cacheWrite:0,total:0}}};
            (async()=>{
                stream.push({type:"start",partial:msg});
                stream.push({type:"text_start",contentIndex:0,partial:msg});
                for(const text of ["DeltaOne","DeltaTwo"]){
                    block.text+=text;
                    stream.push({type:"text_delta",contentIndex:0,delta:text,partial:msg});
                    await wait(text==="DeltaOne" ? "finish" : "settle");
                }
                stream.push({type:"text_end",contentIndex:0,partial:msg,content:block.text});
                stream.push({type:"done",reason:"stop",message:msg});
                stream.end();
            })();
            return stream;
        }});
};'''
for mode in ["regular", "fullscreen"]:
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        ext = root / "working.mjs"
        ext.write_text(plugin)
        if mode=="fullscreen":(root/"embedded-test").touch()
        m, s = pty.openpty()
        fcntl.ioctl(s,termios.TIOCSWINSZ,struct.pack("HHHH",24,72,0,0))
        proc = subprocess.Popen([sys.argv[1], "--offline", "--no-session", "--tui-mode", mode,
                                 "-e", str(ext), "--model", "fixture/demo"],
                                env=dict(_inherited(), HOME=folder, PI_CODING_AGENT_DIR=folder, NO_COLOR="1"),
                                cwd=folder, stdin=s, stdout=s, stderr=s)
        buf=bytearray()
        screen=Screen(72,24)
        def read_output():
            chunk = os.read(m,32768)
            screen.feed(chunk)
            if any("DeltaOneDeltaTwo" in row["text"] for row in screen.snapshot()):
                saw_joined_stream[0]=True
            buf.extend(chunk)
        saw_joined_stream=[False]
        def expect(marker):
            deadline=time.monotonic()+60
            while marker not in buf:
                assert select.select([m],[],[],max(0,deadline-time.monotonic()))[0],(mode,marker,buf[-1400:])
                read_output()
            i=buf.index(marker)+len(marker)
            seen=bytes(buf[:i]);del buf[:i];return seen
        def quiet(forbidden):
            until=time.monotonic()+0.22
            while time.monotonic()<until and select.select([m],[],[],max(0,until-time.monotonic()))[0]:
                read_output()
            assert forbidden not in buf,(mode,forbidden,buf)
        try:
            expect(b"\x1b[7m \x1b[0m")
            os.write(m,b"run\r")
            expect(b"[A] Contacting fixture")
            expect(b"[B] Contacting fixture")
            (root/"dialog").touch()
            expect(b"Modal owns the screen")
            quiet(b"Contacting fixture")
            os.write(m,b"ok\r")
            expect(b"Contacting fixture")
            (root/"hide").touch()
            expect(b"Indicator hidden")
            if mode=="fullscreen":assert (root/"embedded-ready").read_text() in ["[A]","[B]"]
            quiet(b"Contacting fixture")
            (root/"resume").touch()
            seen=expect(b"Message only")
            assert b"[A]" not in seen and b"[B]" not in seen,seen
            (root/"default").touch()
            expect("⠋ Working".encode())
            (root/"stream").touch()
            expect(b"DeltaOne")
            # The turn is still running, so the line stays under the half-written reply.
            expect(b"Working")
            (root/"finish").touch()
            expect(b"DeltaTwo")
            deadline = time.monotonic() + 10
            while not saw_joined_stream[0]:
                assert select.select([m], [], [], max(0, deadline - time.monotonic()))[0], (mode, screen.snapshot())
                read_output()
            (root/"settle").touch()
            # Earlier frames also draw the prompt; wait for the finished reply first.
            expect(b"tok/s")
            # A frame drawn just before the turn ended may still hold the line; the screen may not keep it.
            deadline = time.monotonic() + 10
            while any("Working" in row["text"] for row in screen.snapshot()):
                assert select.select([m], [], [], max(0, deadline - time.monotonic()))[0], (mode, screen.snapshot())
                read_output()
            buf.clear()
            quiet(b"Working")
            os.write(m,b"/quit\r")
            assert drain_wait(proc, 20, m) == 0
        finally:
            if proc.poll() is None:proc.kill()
            os.close(m);os.close(s)
