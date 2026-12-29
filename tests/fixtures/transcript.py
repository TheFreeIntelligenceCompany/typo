"""Observe incremental tool output before completion and replay the saved session."""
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

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    path=root/"transcripts/session.jsonl"
    path.parent.mkdir()
    entries=[dict(type="session",version=3,id="render-test",cwd=tmp)]
    for reason,detail in [("aborted","Request was aborted"),("error","saved failure"),("length","")]:
        entries.append(dict(type="message",id=reason,parentId=entries[-1].get("id") if len(entries)>1 else None,
                            message=dict(role="assistant",content=[],stopReason=reason,errorMessage=detail)))
    path.write_text("".join(json.dumps(e)+"\n" for e in entries))
    custom="--custom" in sys.argv[2:]
    if custom: (root/"custom").touch()
    ext=root/"tool.mjs"
    ext.write_text("""import fs from "node:fs";
    import {Text} from "@earendil-works/pi-tui";
    export default pi=>{
        if (fs.existsSync("custom")) {
            pi.registerMessageRenderer("notice", (message, options, theme) => {
                if (message.role !== "custom" || !message.timestamp || options.outputPad !== 1) throw Error("invalid message");
                return new Text("Notice "+message.details.index+" "+options.expanded,0,0);
            });
            pi.registerEntryRenderer("audit", (entry, options) => new Text("Audit "+entry.data.index+" "+options.expanded,0,0));
            pi.registerMessageRenderer("fallback", () => {throw Error("message issue");});
            pi.registerEntryRenderer("broken", () => {throw Error("entry issue");});
            pi.on("agent_before_settle", () => {
                if(fs.existsSync("notices-added"))return;
                fs.writeFileSync("notices-added","");
                return {entries:[
                    {type:"custom_message",customType:"notice",content:"original notice",display:true,details:{index:1}},
                    {type:"custom_message",customType:"hidden",content:"secret hidden content",display:false},
                    {type:"custom_message",customType:"fallback",content:[{type:"text",text:"Fallback preview"}],display:true},
                    {type:"custom",customType:"audit",data:{index:2}},
                    {type:"custom",customType:"broken",data:null}
                ]};
            });
            pi.registerMarkdownTransformer((markdown, context) => {
                fs.appendFileSync("transform-calls", JSON.stringify(context)+"\\n");
                if (markdown.includes("final visible answer")) return "transformed " + markdown;
                if (context.messageType === "assistant-thinking") throw Error("use original thinking text");
            });
        }
        pi.on("session_start",(event,ctx)=>{
            if(event.reason==="reload")fs.writeFileSync("expanded-after-reload",String(ctx.ui.getToolsExpanded()));
        });
        pi.on("before_provider_request",(event,ctx)=>{ if(fs.existsSync("abort-next"))ctx.abort(); });
        pi.registerShortcut("f6",{description:"Toggle detail from plugin",handler:ctx=>{
            const previous=ctx.ui.getToolsExpanded();
            ctx.ui.setToolsExpanded(!previous);
            fs.appendFileSync("expansion",String(previous)+":"+String(ctx.ui.getToolsExpanded())+"\\n");
        }});
        let customLabel=false;
        pi.registerShortcut("f7",{description:"Change hidden thinking label",handler:ctx=>{
            customLabel=!customLabel;
            ctx.ui.setHiddenThinkingLabel(customLabel?"Reasoning hidden by plugin":undefined);
        }});
        pi.registerTool({
        name:"progress_tool",label:"Progress",description:"Report progress",
        parameters:{type:"object",properties:{}},
        ...(fs.existsSync("custom") && {
            renderCall(args,theme,ctx) {
                if(ctx.toolCallId!=="call1" || ctx.cwd!==process.cwd() || !ctx.argsComplete || !ctx.executionStarted) throw Error("invalid context");
                if(!ctx.state.active)ctx.state.active=true;
                const text=ctx.lastComponent ?? new Text("",0,0);
                text.setText(theme.fg("toolTitle","Plugin call "+ctx.toolCallId));
                return text;
            },
            renderResult(result,options,theme,ctx) {
                if(!ctx.state.active || options.expanded!==ctx.expanded || options.isPartial!==ctx.isPartial) throw Error("invalid render state");
                if(fs.existsSync("broken-renderer")) throw Error("fixture rendering failed");
                const text=ctx.lastComponent ?? new Text("",0,0);
                const raw=result.content[0].text;
                if(options.isPartial && !ctx.state.refreshScheduled){
                    ctx.state.refreshScheduled=true;
                    const refreshWhenObserved=()=>{
                        if(!fs.existsSync("refresh-tool")){setTimeout(refreshWhenObserved,10);return;}
                        ctx.state.refreshed=true;
                        ctx.invalidate();
                    };
                    setTimeout(refreshWhenObserved,10);
                }
                text.setText((options.isPartial && ctx.state.refreshed?"Timer refresh: ":"")+"Plugin "+(options.isPartial?"progress":"complete")+" "+
                    (ctx.lastComponent?"reused":"new")+" "+(options.expanded?raw:raw.split("\\n")[0]));
                return text;
            }
        }),
        async execute(id,args,signal,update){
            update({content:[{type:"text",text:"interim snapshot one"}]});
            while(!fs.existsSync("continue-tool"))await new Promise(r=>setTimeout(r,10));
            update({content:[{type:"text",text:"interim snapshot two"}]});
            while(!fs.existsSync("finish-tool"))await new Promise(r=>setTimeout(r,10));
            return {content:[{type:"text",text:["persisted tool output",...Array.from({length:12},(_,i)=>"tool-line-"+i)].join("\\n")}]};
        }
    });};""")
    curl=root/"curl"
    curl.write_text(f"""#!{sys.executable}
import json,sys
from pathlib import Path
sys.stdin.read()
count=Path("count")
n=int(count.read_text()) if count.exists() else 0
count.write_text(str(n+1))
if n==0:
    m=dict(role="assistant",content="",reasoning_content="working through the request",tool_calls=[dict(id="call1",type="function",function=dict(name="progress_tool",arguments="{{}}"))])
    reason="tool_calls"
elif n==1:
    m=dict(role="assistant",content="final visible answer")
    reason="stop"
else:
    print("data: " + json.dumps(dict(error=dict(message="live failure"))) + "\\n")
    sys.exit(0)
for index, call in enumerate(m.get("tool_calls", [])):
    call["index"] = index
print("data: " + json.dumps(dict(choices=[dict(delta=m,finish_reason=reason)])) + "\\n")
""")
    curl.chmod(0o700)
    def start(hide):
        (root/"settings.json").write_text(json.dumps({"hideThinkingBlock":hide,"retry":{"enabled":False}}))
        master,slave=pty.openpty()
        # Keep the thinking label above the expanded tool output in view.
        rows = 60 if custom else 40
        fcntl.ioctl(slave,termios.TIOCSWINSZ,struct.pack("HHHH",rows,90,0,0))
        proc=subprocess.Popen([sys.argv[1],"--tui-mode","fullscreen","--session",str(path),"-e",str(ext)],
            cwd=root,env=dict(_inherited(),NO_COLOR="" if custom else "1",TERM="xterm-256color",PI_CODING_AGENT_DIR=tmp,OPENROUTER_API_KEY="fixture",PI_OFFLINE="1",
                              PATH=tmp+os.pathsep+os.environ["PATH"]),stdin=slave,stdout=slave,stderr=slave)
        os.close(slave)
        return proc,master
    for hide in (False,True):
        proc,master=start(hide)
        pending=bytearray()
        screen=Screen(90, 60 if custom else 40)
        def until(marker):
            end=time.monotonic()+30
            while marker not in pending:
                assert select.select([master],[],[],max(0,end-time.monotonic()))[0],(marker,pending,proc.poll())
                pending.extend(os.read(master,32768))
            cut=pending.index(marker)+len(marker)
            output=bytes(pending[:cut]);del pending[:cut]
            screen.feed(output)
            return output
        def visible():
            return "\n".join(row["text"] for row in screen.snapshot())
        try:
            restored=until(b"reached its output limit before")
            assert b"Stopped. Send a message to go on." in restored and b"Error: saved failure" in restored
            if not hide:
                until(b"\x1b[7m \x1b[0m")
                os.write(master,b"exercise tool\r")
                first=until(b"interim snapshot one")
                assert b"working through the request" in first and (b"Plugin call call1" if custom else b"progress_tool") in first,first
                if custom:
                    assert b"Plugin progress new interim snapshot one" in first, first
                    # The system theme uses the terminal's default foreground for toolTitle.
                    assert b"\x1b[39mPlugin call call1\x1b[39m" in first, first
                    (root/"refresh-tool").touch()
                    until(b"Timer refresh: Plugin progress reused interim snapshot one")
                (root/"continue-tool").touch()
                second=until(b"interim snapshot two")
                assert "interim snapshot two" in visible() and "interim snapshot one" not in visible(), visible()
                (root/"finish-tool").touch()
                update=until(b"persisted tool output" if custom else b"13 lines")
                if custom:
                    assert b"Plugin progress reused interim snapshot two" in second and b"Plugin complete reused persisted tool output" in update,update
                    assert b"Plugin call" not in path.read_bytes()
                until(b"transformed final visible answer" if custom else b"final visible answer")
                assert ("persisted tool output" if custom else "13 lines") in visible() and "interim snapshot" not in visible(), visible()
                if custom:
                    notices=until(b"renderer failed: entry issue")
                    assert b"Notice 1 false" in notices and b"Audit 2 false" in notices and b"secret hidden content" not in notices,notices
                    assert b"[fallback]" in notices and b"Fallback preview" in notices and b"message issue" not in notices,notices
                until(b"\x1b[7m \x1b[0m")
                os.write(master,b"force error\r")
                error=until(b"Error: live failure")
                until(b"\x1b[7m \x1b[0m")
                assert visible().count("Error: live failure") == 1, visible()
                (root/"abort-next").touch()
                os.write(master,b"abort this provider request\r")
                until(b"Stopped. Send a message to go on.")
                assert b"Request aborted" not in until(b"\x1b[7m \x1b[0m")
                (root/"abort-next").unlink()
            else:
                rest=until(b"Error: live failure")
                assert b"Thinking..." not in rest and b"working through the request" not in rest
                assert (b"Plugin call call1" in rest and b"persisted tool output" in rest if custom else b"progress_tool" in rest)
                assert b"interim snapshot" not in rest and b"final visible answer" in rest
                if custom:
                    assert b"transformed final visible answer" in rest
                    assert b"Notice 1 false" in rest and b"Audit 2 false" in rest and b"secret hidden content" not in rest,rest
                    assert b"transformed final visible answer" not in path.read_bytes()
                    calls = [json.loads(line) for line in (root/"transform-calls").read_text().splitlines()]
                    assert {"user", "assistant", "assistant-thinking"} <= {c["messageType"] for c in calls}
                    # Reasoning is two columns narrower: its bar.
                    assert all(c["availableWidth"] == (86 if c["messageType"] == "assistant-thinking" else 88) for c in calls)
                    assert any(c["messageType"] == "assistant" and not c["isStreaming"] for c in calls)
                assert b"tool-line-11" not in rest
                assert (b"Plugin complete new persisted tool output" if custom else b"13 lines") in rest
                until(b"\x1b[7m \x1b[0m")
                os.write(master,b"draft\x0f")
                expanded=until(b"Tool output: expanded").rsplit(b"\x1b[1;1H",1)[-1]
                until(b"draft\x1b[7m \x1b[0m")
                assert b"tool-line-11" in expanded and b"more lines)" not in expanded,expanded
                if custom:
                    assert b"Notice 1 true" in expanded and b"Audit 2 true" in expanded,expanded
                    os.write(master,b"\x1b[17~")
                    until(b"\x1b[1;1H")
                    compact=until(b"draft\x1b[7m \x1b[0m")
                    assert b"persisted tool output" in compact and b"tool-line-11" not in compact,compact
                    os.write(master,b"\x1b[17~")
                    until(b"\x1b[1;1H")
                    assert b"tool-line-11" in until(b"draft\x1b[7m \x1b[0m")
                    assert (root/"expansion").read_text().splitlines()==["true:false","false:true"]
                    os.write(master,b"\x1b[18~")
                    until(b"\x1b[1;1H")
                    relabeled=until(b"draft\x1b[7m \x1b[0m")
                    assert b"Reasoning hidden by plugin" in relabeled and b"Thinking..." not in relabeled,relabeled
                    os.write(master,b"\x1b[18~")
                    until(b"\x1b[1;1H")
                    assert b"Reasoning hidden by plugin" not in until(b"draft\x1b[7m \x1b[0m")
                    (root/"broken-renderer").touch()
                os.write(master,b"\x14")
                visible=until(b"draft\x1b[7m \x1b[0m")
                assert b"working through the request" in visible and b"Thinking..." not in visible
                if custom:
                    assert b"Plugin call call1" in visible and b"Plugin complete" not in visible and b"persisted tool output" in visible
                assert not json.loads((root/"settings.json").read_text())["hideThinkingBlock"]
                os.write(master,b"\x03")
                if custom:
                    os.write(master,b"/reload\r")
                    until(b"Reloaded keybindings, extensions, skills, prompts, themes, and context files")
                    until(b"\x1b[7m \x1b[0m")
                    assert (root/"expanded-after-reload").read_text()=="true"
            os.write(master,b"/quit\r")
            # Fullscreen exit replays the transcript. Continue consuming terminal
            # output while the child finishes, as an attached terminal would.
            deadline=time.monotonic()+10
            while proc.poll() is None:
                remaining=deadline-time.monotonic()
                assert remaining>0
                if select.select([master],[],[],min(remaining,0.1))[0]:
                    try:
                        if not os.read(master,32768): break
                    except OSError:
                        break
            assert proc.wait(timeout=max(0.1,deadline-time.monotonic()))==0
        finally:
            proc.kill()
            proc.wait()
            os.close(master)
